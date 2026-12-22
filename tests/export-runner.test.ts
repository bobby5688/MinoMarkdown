import { beforeEach, describe, expect, it, vi } from 'vitest'

const calls = vi.hoisted(() => ({ list: [] as { command: string; args: Record<string, unknown> }[], answers: {} as Record<string, (args: Record<string, unknown>) => unknown> }))
vi.mock('@tauri-apps/api/core', () => ({
  isTauri: () => true,
  invoke: async (command: string, args: Record<string, unknown> = {}) => { calls.list.push({ command, args }); return calls.answers[command]?.(args) },
}))

import { runExport } from '../src/app/exportRunner'
import { defaultReadingSettings } from '../src/app/readingSettings'
import { pageImageFiles } from '../src/features/export/pageImages'

const png = Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='), (character) => character.charCodeAt(0))
const job = (patch: object) => { calls.answers.cli_job = () => ({ name: '笔记.md', kind: 'markdown', source: '# 标题\n\n正文', to: 'html', settings: { ...defaultReadingSettings, theme: 'kraft' }, ...patch }) }
const last = () => calls.list.at(-1)!

beforeEach(() => {
  calls.list = []
  calls.answers = { cli_images: () => [], read_staged: () => png.buffer, read_app_asset: () => { throw new Error('ASSET_NOT_FOUND') } }
  vi.stubGlobal('matchMedia', () => ({ matches: false }))
})

describe('mino export (T152)', () => {
  it('asks Rust for the images in two lists and ends once', async () => {
    job({ source: '# 标题\n\n![图](a.png)\n\n<img src="b.png">\n\n![矢量](c.svg)' })
    calls.answers.cli_images = () => [{ url: 'a.png', mime: 'image/png', staged: 'staged-1' }]
    await runExport()
    const images = calls.list.find((call) => call.command === 'cli_images')!.args as { diskAssets: { url: string }[]; pageImages: { url: string }[] }
    expect(images.diskAssets.map((image) => image.url)).toEqual(['a.png'])
    expect(images.pageImages.map((image) => image.url)).toEqual(['c.svg', 'b.png'])
    // Rust did not return the SVG, so it is missing.
    expect(calls.list.filter((call) => /^cli_f/.test(call.command))).toEqual([{ command: 'cli_fail', args: { code: 'IMAGE_MISSING', detail: 'c.svg' } }])
  })

  it('finishes with the page and the paper color of the style', async () => {
    job({ source: '# 标题\n\n![图](a.png)' })
    calls.answers.cli_images = () => [{ url: 'a.png', mime: 'image/png', staged: 'staged-1' }]
    await runExport()
    expect(last().command).toBe('cli_finish')
    expect(last().args.html).toContain('标题')
    expect(last().args.html).toContain('data:image/png;base64,')
    expect(last().args.paper).toMatch(/^#[0-9a-f]{6}$/i)
    expect(last().args).toMatchObject({ omittedHtml: 0, failedDiagrams: 0 })
  })

  it('shows a table file as a table and never asks for images of a file that is not Markdown', async () => {
    job({ name: 'a.csv', kind: 'code', source: '甲,乙\n1,2\n' })
    await runExport()
    expect(last().command).toBe('cli_finish')
    expect(last().args.html).toContain('<table')
    expect(calls.list.some((call) => call.command === 'cli_images')).toBe(false)
  })

  it('names a remote image instead of loading it', async () => {
    job({ source: '![远程](https://example.com/x.png)' })
    await runExport()
    expect(last()).toEqual({ command: 'cli_fail', args: { code: 'IMAGE_MISSING', detail: 'https://example.com/x.png' } })
  })

  it('reports the code a command failed with', async () => {
    job({})
    calls.answers.cli_images = () => { throw 'SNAPSHOT_TOO_LARGE' }
    await runExport()
    expect(last()).toEqual({ command: 'cli_fail', args: { code: 'SNAPSHOT_TOO_LARGE', detail: null } })
  })

  it('lists each image once', () => {
    const image = (url: string) => ({ url, relative: url })
    expect(pageImageFiles([image('a.png'), image('b.SVG')], [image('a.png'), image('c.png'), image('c.png')])).toEqual({ diskAssets: [image('a.png')], pageImages: [image('b.SVG'), image('c.png')] })
  })
})
