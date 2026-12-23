import { isWindows } from '../core/platform'
import { invoke } from '@tauri-apps/api/core'
import { renderCodePreviewAsync, renderTextPreviewAsync } from '../core/markdown/analysisClient'
import { titleOf, type DocumentKind } from '../features/document/kinds'
import { readAppAsset } from '../features/export/appAssets'
import type { DocumentScript } from '../features/reading/script'
import type { ReadingStyle } from '../features/reading/styles'
import { readStaged, type StagedAsset } from './binary'
import type { ReadingSettings } from './readingSettings'
import { renderReadingPage, type ReadingPage, type ReadingPageInput } from './readingPage'

export type DocumentPageInput = {
  kind: Exclude<DocumentKind, 'pdf'>
  name: string
  /** The Markdown, or the text of a text or source file. */
  source: string
  /** The images of a Markdown document, staged by Rust. */
  assets: readonly StagedAsset[]
  /** The separator of a source file shown as a table. */
  delimiter: ',' | '\t' | null
  settings: ReadingSettings
  style: ReadingStyle
  script: DocumentScript
  mode: ReadingPageInput['mode']
}

/** The page of a document as it is exported: by a window (HTML, PDF, print) and by `mino export` (T152). */
export async function renderDocumentPage({ kind, name, source, assets, delimiter, settings, style, script, mode }: DocumentPageInput): Promise<ReadingPage> {
  // Printing goes through WebKit and AppKit; `windowsWords.ts` says what to do instead.
  if (isWindows && mode !== 'html') throw new Error('UNSUPPORTED_PLATFORM')
  // A text or source file has no images and is not Markdown: its own renderer makes the body (T88).
  const bodyHtml = kind === 'text' ? await renderTextPreviewAsync(source) : kind === 'code' ? await renderCodePreviewAsync(source, name, delimiter) : undefined
  const images = new Map(await Promise.all(assets.map(async (asset) => [asset.url, { bytes: await readStaged(asset.staged), mime: asset.mime }] as const)))
  // The page carries the reading style, typography and only the font subsets its characters need (T59).
  return renderReadingPage({
    source, bodyHtml, title: titleOf(name), images, settings, style, script, mode,
    readAsset: (path) => readAppAsset(path, (assetPath) => invoke<ArrayBuffer>('read_app_asset', { path: assetPath })),
  })
}
