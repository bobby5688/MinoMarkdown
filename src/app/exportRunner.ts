import { invoke } from '@tauri-apps/api/core'
import { htmlImageFilesInAsync, imageUrlsInAsync } from '../core/markdown/analysisClient'
import { localAssetPath } from '../core/markdown/htmlFragments'
import { delimiterOf } from '../features/document/kinds'
import { pageImageFiles } from '../features/export/pageImages'
import { dominantScript } from '../features/reading/script'
import type { StagedAsset } from './binary'
import { renderDocumentPage, type DocumentPageInput } from './exportPage'
import { activeStyle, type ReadingSettings } from './readingSettings'

type Job = { name: string; kind: DocumentPageInput['kind']; source: string; to: 'html' | 'pdf'; settings: ReadingSettings }

/** Images are named by their address in the document; Rust reads them under the document's grant and ends the export when one is missing. */
async function documentImages(source: string): Promise<StagedAsset[]> {
  const files = (await imageUrlsInAsync(source)).map((url) => {
    const relative = localAssetPath(url)
    // A page carries its images, and nothing is fetched for it.
    if (!relative) throw new MissingImage(url)
    return { url, relative }
  })
  const assets = await invoke<StagedAsset[]>('cli_images', pageImageFiles(files, await htmlImageFilesInAsync(source)))
  // Rust leaves out an SVG it cannot read, as it does for raw HTML images; one the Markdown shows must be there.
  const read = new Set(assets.map((asset) => asset.url))
  const missing = files.find((file) => !read.has(file.url))
  if (missing) throw new MissingImage(missing.url)
  return assets
}

class MissingImage extends Error {
  constructor(readonly url: string) { super('IMAGE_MISSING') }
}

/** What the hidden window of `mino export` does (T152): draw the page and hand it to Rust, which writes it and ends the process. */
export async function runExport(): Promise<void> {
  try {
    const { name, kind, source, to, settings } = await invoke<Job>('cli_job')
    const page = await renderDocumentPage({
      kind, name, source, settings, mode: to, assets: kind === 'markdown' ? await documentImages(source) : [],
      delimiter: delimiterOf(name), script: dominantScript(source),
      style: activeStyle(settings, matchMedia('(prefers-color-scheme: dark)').matches),
    })
    await invoke('cli_finish', { html: page.html, paper: page.paper, omittedHtml: page.omittedHtml, failedDiagrams: page.failedDiagrams, fontFallback: page.fontFallback })
  } catch (error) {
    await invoke('cli_fail', { code: error instanceof Error ? error.message : String(error), detail: error instanceof MissingImage ? error.url : null })
  }
}
