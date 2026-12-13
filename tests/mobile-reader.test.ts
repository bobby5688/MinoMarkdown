// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { ReaderApp } from '../mobile/src/App'
import type { ComputerView, Label, ListPage, OfflineEntry, ReaderApi, RemoteDocument } from '../mobile/src/api'
import { messageFor } from '../mobile/src/messages'
import { imageRequest, sniffImage } from '../mobile/src/page'
import { readingSettingsFor, validLook } from '../mobile/src/look'
import { dayNightOf, themeFor } from '../mobile/src/Appearance'
import { forgetComputer, isAway, MAX_RECENT, readingPosition, recentFiles, rememberRecent, savePosition } from '../mobile/src/memory'
import { renderExport } from '../src/features/export/renderHtml'

/** When each copy of the fake was saved, oldest first: fixed, because documents are also fetched ahead at any moment. */
const SAVED_ORDER = ['a.md', 'b.md', '笔记/d.md', '笔记/c.md']
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
// This jsdom page has no storage of its own; the phone keeps its look, recent files and positions in the webview's.
const stored = new Map<string, string>()
// The screens follow the phone's language; these tests read the Chinese text.
beforeAll(() => {
  Object.defineProperty(window.navigator, 'language', { value: 'zh-CN', configurable: true })
  Object.defineProperty(window, 'localStorage', { configurable: true, value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => { stored.set(key, value) } } })
})

/**
 * Stands in for `reader.rs` and a Mac sharing one folder with a subfolder and two pages of files. `state.away` makes
 * the Mac unreachable, with the copies of what was read before; `change()` answers the pending `watch`.
 */
function fakeApi(options: { failInfo?: string; paired?: boolean; openFiles?: { root: string; path: string }[]; modified?: Record<string, number>; canDelete?: boolean } = {}) {
  const computers: ComputerView[] = options.paired ? [{ id: 'mac-1', name: '书房的 Mac', address: '192.168.1.160:47615' }] : []
  const calls: string[] = []
  const tree: Record<string, ListPage[]> = {
    '': [{ entries: [{ name: '笔记', directory: true }, { name: 'a.md', directory: false }], nextOffset: 2 }, { entries: [{ name: 'b.md', directory: false }], nextOffset: null }],
    '笔记': [{ entries: [{ name: 'c.md', directory: false }, { name: 'd.md', directory: false }], nextOffset: null }],
  }
  let failInfo = options.failInfo ?? null
  const state = { away: false, version: 1 }
  const copies = new Map<string, OfflineEntry & { document: RemoteDocument }>()
  let watching: ((changed: unknown[]) => void)[] = []
  const change = () => { state.version += 1; const pending = watching; watching = []; pending.forEach((answer) => answer([{}])) }
  const api: ReaderApi = {
    async computers() { return computers.map((computer) => ({ ...computer })) },
    async nearby() { return [{ id: 'mac-1', name: '书房的 Mac', address: '192.168.1.160:47615', paired: computers.length > 0 }, { id: 'mac-2', name: '客厅的 Mac', address: '192.168.1.9:47615', paired: false }] },
    async pair(address, password) {
      calls.push(`pair ${address} ${password}`)
      if (password !== '书房 1234') throw 'WRONG_PASSWORD'
      const computer = { id: 'mac-1', name: '书房的 Mac', address }
      computers.splice(0, computers.length, computer)
      failInfo = null
      return computer
    },
    async forget(id) { calls.push(`forget ${id}`); computers.splice(computers.findIndex((computer) => computer.id === id), 1) },
    async setAddress(id, address) { calls.push(`address ${id} ${address}`); failInfo = null; return computers[0] },
    async request<T>(id: string, operation: string, body: Record<string, unknown>, label?: Label): Promise<T> {
      calls.push(`${operation} ${JSON.stringify(body)}`)
      if (state.away) throw 'UNREACHABLE'
      if (operation === 'watch') return new Promise((answer) => { watching.push((changed) => answer({ changed } as T)) })
      if (operation === 'search') return { hits: [{ path: 'b.md', name: 'b.md', line: 3, snippet: '找到的一行', occurrence: 0 }, { path: '笔记/c.md', name: 'c.md', line: 1, snippet: '另一行', occurrence: 0 }], truncated: false, skipped: 0 } as T
      if (operation === 'info') {
        if (failInfo) throw failInfo
        return { name: '书房的 Mac', protocol: 2, computerId: id, reading: {}, roots: [{ id: 'root-1', name: 'Notes', open: true }], openFiles: options.openFiles, canDelete: options.canDelete } as T
      }
      if (operation === 'trash') {
        const path = body.path as string
        for (const pages of Object.values(tree)) for (const page of pages) page.entries = page.entries.filter((entry) => entry.name !== path.split('/').pop())
        return {} as T
      }
      if (operation === 'list') {
        const page = tree[body.path as string][(body.offset as number) === 0 ? 0 : 1]
        return { ...page, entries: page.entries.map((entry) => ({ ...entry, modified: options.modified?.[entry.name] })) } as T
      }
      if (operation === 'file') {
        const document: RemoteDocument = { kind: 'markdown', size: 5, revision: `r${state.version}`, text: `# ${body.path} v${state.version}\n\n## 第二节\n\n![图](pic%20one.png)\n\n![缺](gone.png)` }
        copies.set(`${id}|${body.root}|${body.path}`, { id, computer: label?.computer ?? '', root: body.root as string, rootName: label?.rootName ?? '', path: body.path as string, saved: 1_765_400_000 + SAVED_ORDER.indexOf(body.path as string), size: 2048, document })
        return document as T
      }
      throw 'INVALID_REQUEST'
    },
    async image(id, root, document, reference, owner) {
      calls.push(`image ${id} ${root} ${document} ${reference} ${owner}`)
      if (reference === 'gone.png') throw 'NOT_FOUND'
      return PNG
    },
    async range() { throw 'INVALID_RANGE' },
    // No font comes from the Mac in these tests: the page then uses the system's fonts.
    async asset() { throw 'NOT_FOUND' },
    async offline(id, root, path) { const copy = copies.get(`${id}|${root}|${path}`); return copy ? { saved: copy.saved, document: copy.document } : null },
    async offlineList() { return [...copies.values()].map(({ document: _document, ...entry }) => entry).sort((a, b) => b.saved - a.saved) },
    async offlineDelete(places) { calls.push(`delete ${places.map((place) => place.path).join(',')}`); places.forEach((place) => copies.delete(`${place.id}|${place.root}|${place.path}`)) },
    async offlineClear() { calls.push('clear'); copies.clear() },
  }
  return { api, calls, computers, state, change }
}

let root: Root | null = null
let host: HTMLElement | null = null
afterEach(() => { act(() => root?.unmount()); host?.remove(); root = null; host = null; window.history.replaceState(null, ''); stored.clear() })

/** `syncAfterMs`: when the copy of whole folders starts; off unless a test is about it. */
async function show(api: ReaderApi, syncAfterMs = Infinity) {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  await act(async () => { root!.render(createElement(ReaderApp, { api, syncAfterMs })) })
  return host
}
const button = (page: HTMLElement, text: string) => [...page.querySelectorAll('button')].find((item) => item.textContent?.includes(text))!
const click = async (element: HTMLElement) => { await act(async () => { element.click() }) }
async function type(input: HTMLInputElement, text: string) {
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}
/** The phone's back gesture: the page's history goes back and `popstate` arrives. */
async function goBack() { await act(async () => { window.history.back(); await new Promise((resolve) => window.addEventListener('popstate', resolve, { once: true })) }) }

describe('Mino Reader reading page', () => {
  it('knows an image by its bytes and asks for it against the document or the top of the shared folder', () => {
    expect(sniffImage(PNG)).toBe('image/png')
    expect(sniffImage(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]))).toBe('image/jpeg')
    expect(sniffImage(new TextEncoder().encode('<?xml version="1.0"?>\n<svg xmlns="http://www.w3.org/2000/svg"/>'))).toBe('image/svg+xml')
    expect(sniffImage(new TextEncoder().encode('<html><script>'))).toBeNull()
    expect(imageRequest('笔记/c.md', 'assets/a.png')).toEqual({ document: '笔记/c.md', reference: 'assets/a.png' })
    expect(imageRequest('笔记/c.md', '/assets/a.png')).toEqual({ document: '', reference: 'assets/a.png' })
    expect(imageRequest('c.md', 'https://example.com/a.png')).toBeNull()
    expect(imageRequest('c.md', 'data:image/png;base64,AA==')).toBeNull()
  })

  it('reads with the computer’s settings and the phone’s own changes, dropping anything invalid', () => {
    expect(validLook({ theme: 'nope', dayTheme: 'dark', nightTheme: 'dark', layout: 'academic', editorFontSize: 99 })).toEqual({ nightTheme: 'dark', layout: 'academic' })
    const settings = readingSettingsFor({ theme: 'paper', editorFontSize: 18, codeFont: 42, unknown: true }, { editorFontSize: 16 })
    expect([settings.theme, settings.editorFontSize, settings.codeFont]).toEqual(['paper', 16, 'auto'])
    expect('unknown' in settings).toBe(false)
    expect(dayNightOf('system')).toBe('system')
    expect(validLook({ theme: 'midnight', dayTheme: 'moon', nightTheme: 'pine' })).toEqual({ theme: 'dark', dayTheme: 'moon', nightTheme: 'charcoal' })
    expect(dayNightOf('dark')).toBe('night')
    expect(dayNightOf('moon')).toBe('day')
    expect(themeFor('day', { dayTheme: 'xuan', nightTheme: 'dark' })).toEqual({ theme: 'xuan' })
  })

  it('a page being read leaves out an image it cannot have; an export still stops', async () => {
    const markdown = '![缺](gone.png)\n\n正文'
    await expect(renderExport(markdown, 't', async () => null)).rejects.toThrow('图片无法内嵌')
    const page = await renderExport(markdown, 't', async () => null, new Map(), { skipMissingImages: true })
    expect(page.html).toContain('正文')
    expect(page.html).not.toContain('gone.png')
  })

  it('remembers recent files and reading positions within limits, and forgets a computer whole', () => {
    expect(isAway('UNREACHABLE')).toBe(true)
    expect(isAway('CERTIFICATE_MISMATCH')).toBe(true)
    expect(isAway('NOT_FOUND')).toBe(false)
    const root = { id: 'root-1', name: 'Notes' }
    for (let index = 0; index < MAX_RECENT + 5; index += 1) rememberRecent({ id: index % 2 ? 'mac-1' : 'mac-2', computer: 'Mac', root, path: `${index}.md`, at: index })
    rememberRecent({ id: 'mac-1', computer: 'Mac', root, path: '23.md', at: 99 })
    const recent = recentFiles()
    expect(recent).toHaveLength(MAX_RECENT)
    expect(recent.map((file) => file.path).slice(0, 3)).toEqual(['23.md', '24.md', '22.md'])

    savePosition('mac-1|root-1|a.md', 0.42)
    savePosition('mac-1|root-1|b.pdf', { page: 3, offset: 0.5 })
    savePosition('mac-2|root-1|a.md', 0.1)
    savePosition('mac-1|root-1|bad.md', 7)
    expect(readingPosition('mac-1|root-1|a.md')).toBe(0.42)
    expect(readingPosition('mac-1|root-1|b.pdf')).toEqual({ page: 3, offset: 0.5 })
    expect(readingPosition('mac-1|root-1|bad.md')).toBeNull()
    stored.set('mino-reader-positions', '{broken')
    expect(readingPosition('mac-1|root-1|a.md')).toBeNull()
    savePosition('mac-1|root-1|a.md', 0.42)
    savePosition('mac-2|root-1|a.md', 0.1)

    expect(forgetComputer('mac-1').every((file) => file.id === 'mac-2')).toBe(true)
    expect(readingPosition('mac-1|root-1|a.md')).toBeNull()
    expect(readingPosition('mac-2|root-1|a.md')).toBe(0.1)
  })
})

describe('Mino Reader', () => {
  // The one reading frame (frame.ts), outside the app's own element; its page is written into it, not loaded.
  const readingFrame = () => document.querySelector<HTMLIFrameElement>('iframe.reading-frame')
  const shownPage = () => { const frame = readingFrame(); return frame && frame.style.display !== 'none' ? frame.contentDocument?.documentElement.outerHTML ?? null : null }
  const names = (page: HTMLElement) => [...page.querySelectorAll('.tree .name')].map((item) => item.textContent)

  it('finds a Mac nearby, connects with its password, then opens a shared folder as a tree and reads a file', async () => {
    const { api, calls } = fakeApi()
    const page = await show(api)
    expect(page.textContent).toContain('附近的电脑')
    await vi.waitFor(() => expect(page.textContent).toContain('客厅的 Mac'))
    await click(button(page, '书房的 Mac'))
    const password = page.querySelector<HTMLInputElement>('.sheet.connect input')!
    expect(password.type).toBe('password')
    await type(password, '错的密码')
    await click(page.querySelector<HTMLElement>('.sheet.connect button[type="submit"]')!)
    expect(page.querySelector('[role="alert"]')?.textContent).toContain('密码不对')
    await type(password, '书房 1234')
    await click(page.querySelector<HTMLElement>('.sheet.connect button[type="submit"]')!)
    expect(calls).toContain('pair 192.168.1.160:47615 书房 1234')
    expect(page.querySelector('.sheet.connect')).toBeNull()
    // Connected: the computer is listed with its folders, the one open in Mino marked as such.
    expect(page.querySelector('.computer strong')?.textContent).toBe('书房的 Mac')
    expect(page.querySelector('.computer .reach')?.textContent).toBe('已连接')
    expect(button(page, 'Notes').textContent).toContain('在 Mino 里打开着')
    expect(page.textContent).not.toContain('书房的 Mac192.168.1.160')

    await click(button(page, 'Notes'))
    expect(names(page)).toEqual(['笔记', 'a.md'])
    await click(button(page, '加载更多'))
    expect(names(page)).toEqual(['笔记', 'a.md', 'b.md'])
    // A folder opens in place, under its name; closing it hides its files again.
    await click(button(page, '笔记'))
    expect(calls).toContain('list {"root":"root-1","path":"笔记","offset":0}')
    expect(names(page)).toEqual(['笔记', 'c.md', 'd.md', 'a.md', 'b.md'])
    await click(button(page, '笔记'))
    expect(names(page)).toEqual(['笔记', 'a.md', 'b.md'])
    await click(button(page, '笔记'))
    expect(calls.filter((call) => call.startsWith('list {"root":"root-1","path":"笔记"'))).toHaveLength(1)

    await click(button(page, 'c.md'))
    // The page is the desktop's exported page: the image the Mac gave is inside it, the missing one is left out.
    await vi.waitFor(() => expect(shownPage()).toContain('笔记/c.md v1</h1>'), { timeout: 15000 })
    expect(calls).toContain('image mac-1 root-1 笔记/c.md pic one.png 笔记/c.md')
    expect(shownPage()).toContain('src="data:image/png;base64,')
    expect(shownPage()).not.toContain('gone.png')
    expect(readingFrame()!.getAttribute('sandbox')).toBe('allow-same-origin')
    expect(calls).toContain('file {"root":"root-1","path":"笔记/c.md"}')

    // The next file in the folder, from the bottom bar; back still goes to the tree, as it was left.
    await click(page.querySelector<HTMLElement>('.sibling.is-next')!)
    await vi.waitFor(() => expect(shownPage()).toContain('笔记/d.md v1</h1>'), { timeout: 15000 })
    expect(page.querySelector<HTMLButtonElement>('.sibling.is-next')!.disabled).toBe(true)

    // The “阿” panel: night and wider lines are the phone's own choice, kept for the next start.
    await click(page.querySelector<HTMLElement>('.tool.look')!)
    await click(button(page, '夜间'))
    await click(button(page, '宽松'))
    expect(JSON.parse(window.localStorage.getItem('mino-reader-look')!)).toEqual({ theme: 'dark', editorLineHeight: 'relaxed' })
    await vi.waitFor(() => expect(shownPage()).toContain('color-scheme:dark'), { timeout: 15000 })
    await click(button(page, '恢复电脑上的设置'))
    expect(window.localStorage.getItem('mino-reader-look')).toBe('{}')
    // The back gesture closes the panel first and stays on the file.
    await goBack()
    expect(page.querySelector('.sheet')).toBeNull()
    expect(shownPage()).toContain('笔记/d.md v1</h1>')

    await goBack()
    expect(names(page)).toEqual(['笔记', 'c.md', 'd.md', 'a.md', 'b.md'])
    await goBack()
    expect(page.textContent).toContain('最近阅读')
  })

  it('connects by itself to a computer paired before, reads an offline copy while it is away, and says when a file changed', async () => {
    const { api, calls, state, change } = fakeApi({ paired: true })
    const page = await show(api)
    await vi.waitFor(() => expect(page.querySelector('.computer .reach')?.textContent).toBe('已连接'))
    expect(calls[0]).toBe('info {}')
    await click(button(page, 'Notes'))
    await click(button(page, 'a.md'))
    await vi.waitFor(() => expect(shownPage()).toContain('a.md v1</h1>'), { timeout: 15000 })
    await goBack()
    await goBack()
    // The files read lately are folded under one line until unfolded; the phone remembers it.
    expect(page.textContent).toContain('最近阅读')
    expect(button(page, 'a.md书房的 Mac › Notes')).toBeUndefined()
    await click(button(page, '最近阅读'))
    expect(button(page, 'a.md书房的 Mac › Notes')).toBeTruthy()

    // The Mac is away: the copy read before is shown, with no banner (the reader knows).
    state.away = true
    await click(button(page, 'a.md书房的 Mac › Notes'))
    await vi.waitFor(() => expect(shownPage()).toContain('a.md v1</h1>'), { timeout: 15000 })
    expect(page.querySelector('.notice')).toBeNull()

    // Back again: the file is read from the Mac and watched; a change there offers a refresh.
    state.away = false
    await goBack()
    await click(button(page, 'a.md书房的 Mac › Notes'))
    await vi.waitFor(() => expect(calls).toContain('watch {"files":[{"root":"root-1","path":"a.md","revision":"r1"}]}'))
    expect(page.querySelector('.notice')).toBeNull()
    await act(async () => { change() })
    await click(button(page, '文件已更新，点此刷新'))
    await vi.waitFor(() => expect(shownPage()).toContain('a.md v2</h1>'), { timeout: 15000 })
    expect(page.querySelector('.notice')).toBeNull()
  })

  it('searches a shared folder on the Mac, and keeps the results on the way back', async () => {
    const { api, calls } = fakeApi({ paired: true })
    const page = await show(api)
    await vi.waitFor(() => expect(button(page, 'Notes')).toBeTruthy())
    await click(button(page, 'Notes'))
    await click(page.querySelector<HTMLElement>('.bar .tool')!)
    await type(page.querySelector<HTMLInputElement>('.search input')!, '一行')
    await click(page.querySelector<HTMLElement>('.search button')!)
    expect(calls).toContain('search {"root":"root-1","query":"一行"}')
    expect([...page.querySelectorAll('.hits strong')].map((item) => item.textContent)).toEqual(['b.md', 'c.md'])
    await click(button(page, 'c.md'))
    await vi.waitFor(() => expect(shownPage()).toContain('笔记/c.md v1</h1>'), { timeout: 15000 })
    await goBack()
    expect([...page.querySelectorAll('.hits strong')].map((item) => item.textContent)).toEqual(['b.md', 'c.md'])
  })

  it('lists the documents kept on the phone, and deletes one, several, or all of them', async () => {
    const { api, calls } = fakeApi({ paired: true })
    const page = await show(api)
    await vi.waitFor(() => expect(button(page, 'Notes')).toBeTruthy())
    await click(button(page, 'Notes'))
    for (const name of ['a.md', 'b.md']) {
      if (name === 'b.md') await click(button(page, '加载更多'))
      await click(button(page, name))
      await vi.waitFor(() => expect(shownPage()).toContain(`${name} v1</h1>`), { timeout: 15000 })
      await goBack()
    }
    await click(button(page, '笔记'))
    await click(button(page, 'c.md'))
    await vi.waitFor(() => expect(shownPage()).toContain('c.md v1</h1>'), { timeout: 15000 })
    await goBack()
    await goBack()

    await click(page.querySelector<HTMLElement>('.home-bar .tool')!)
    // d.md was never opened: it was fetched ahead when its folder was opened in the tree.
    await vi.waitFor(() => expect([...page.querySelectorAll('.offline-list strong')].map((item) => item.textContent)).toEqual(['c.md', 'd.md', 'b.md', 'a.md']))
    expect(page.querySelector('.offline-summary')?.textContent).toContain('4 篇，共 8.0 KB')
    expect(page.querySelector('.offline-list small')?.textContent).toBe('书房的 Mac › Notes › 笔记')

    // One, with the bin beside it, after saying yes.
    await click(page.querySelector<HTMLElement>('.offline-list .tool')!)
    expect(page.querySelector('.sheet.confirm')?.textContent).toContain('删除“c.md”的离线副本？')
    await click(button(page, '取消'))
    expect(page.querySelectorAll('.offline-list li')).toHaveLength(4)
    await click(page.querySelector<HTMLElement>('.offline-list .tool')!)
    await click(page.querySelector<HTMLElement>('.sheet.confirm .danger-fill')!)
    expect(calls).toContain('delete 笔记/c.md')
    await vi.waitFor(() => expect(page.querySelectorAll('.offline-list li')).toHaveLength(3))
    expect(recentFiles().map((file) => file.path)).toEqual(['b.md', 'a.md'])

    // Several, chosen one by one.
    await click(button(page, '选择'))
    expect(button(page, '删除所选（0）').disabled).toBe(true)
    await click(button(page, 'a.md'))
    expect(button(page, '删除所选（1）').disabled).toBe(false)
    await click(button(page, '全选'))
    await click(button(page, '删除所选（3）'))
    expect(page.querySelector('.sheet.confirm')?.textContent).toContain('删除这 3 篇离线文档？')
    await click(page.querySelector<HTMLElement>('.sheet.confirm .danger-fill')!)
    expect(calls).toContain('delete 笔记/d.md,b.md,a.md')
    await vi.waitFor(() => expect(page.textContent).toContain('还没有离线文档'))
  })

  it('deletes every offline document at once, and opens a copy from the list', async () => {
    const { api, calls, state } = fakeApi({ paired: true })
    const page = await show(api)
    await vi.waitFor(() => expect(button(page, 'Notes')).toBeTruthy())
    await click(button(page, 'Notes'))
    await click(button(page, 'a.md'))
    await vi.waitFor(() => expect(shownPage()).toContain('a.md v1</h1>'), { timeout: 15000 })
    await goBack()
    await goBack()
    await click(page.querySelector<HTMLElement>('.home-bar .tool')!)
    await vi.waitFor(() => expect(page.querySelectorAll('.offline-list li')).toHaveLength(1))
    state.away = true
    await click(button(page, 'a.md'))
    await vi.waitFor(() => expect(shownPage()).toContain('a.md v1</h1>'), { timeout: 15000 })
    await goBack()
    await click(button(page, '全部删除'))
    expect(page.querySelector('.sheet.confirm')?.textContent).toContain('删除手机上的全部离线文档和最近阅读记录？')
    await click(page.querySelector<HTMLElement>('.sheet.confirm .danger-fill')!)
    expect(calls).toContain('clear')
    await vi.waitFor(() => expect(page.textContent).toContain('还没有离线文档'))
    // The files read lately went with their copies.
    await goBack()
    expect(page.textContent).not.toContain('最近阅读')
  })

  it('asks for the password again when the Mac removed the phone, and lets an address be typed', async () => {
    const { api, calls } = fakeApi({ paired: true, failInfo: 'UNAUTHORIZED' })
    const page = await show(api)
    await vi.waitFor(() => expect(page.querySelector('.computer .reach')?.textContent).toBe('电脑移除了这台手机'))
    await click(button(page, '重新输入密码'))
    await type(page.querySelector<HTMLInputElement>('.sheet.connect input')!, '书房 1234')
    await click(page.querySelector<HTMLElement>('.sheet.connect button[type="submit"]')!)
    expect(calls).toContain('pair 192.168.1.160:47615 书房 1234')
    await vi.waitFor(() => expect(page.querySelector('.computer .reach')?.textContent).toBe('已连接'))

    await type(page.querySelector<HTMLInputElement>('.more-actions input')!, '10.0.2.2')
    await click(button(page, '改用这个地址'))
    expect(calls).toContain('address mac-1 10.0.2.2')
    await click(button(page, '删除这台电脑'))
    expect(calls).toContain('forget mac-1')
    expect(page.querySelector('.computer')).toBeNull()
  })

  it('lists the documents open in Mino on the home screen, and reads them one after another', async () => {
    const { api, calls } = fakeApi({ paired: true, openFiles: [{ root: 'root-1', path: '笔记/c.md' }, { root: 'root-1', path: 'a.md' }, { root: 'gone', path: 'x.md' }] })
    const page = await show(api)
    await vi.waitFor(() => expect(page.textContent).toContain('在 Mino 里打开着的文档'))
    // They are fetched ahead, with no tap, so they open at once and stay readable when the Mac is away.
    await vi.waitFor(() => expect(calls).toEqual(expect.arrayContaining(['file {"root":"root-1","path":"笔记/c.md"}', 'file {"root":"root-1","path":"a.md"}'])), { timeout: 15000 })
    // Folded under one line with their number, until unfolded.
    expect(page.querySelector('.open-files')).toBeNull()
    expect(button(page, '在 Mino 里打开着的文档').textContent).toContain('2')
    await click(button(page, '在 Mino 里打开着的文档'))
    expect([...page.querySelectorAll('.open-files strong')].map((item) => item.textContent)).toEqual(['c.md', 'a.md'])
    expect(page.querySelector('.open-files small')?.textContent).toBe('Notes › 笔记')
    await click(button(page, 'c.mdNotes › 笔记'))
    await vi.waitFor(() => expect(shownPage()).toContain('笔记/c.md v1</h1>'), { timeout: 15000 })
    expect(page.querySelector<HTMLButtonElement>('.sibling')!.disabled).toBe(true)
    await click(page.querySelector<HTMLElement>('.sibling.is-next')!)
    await vi.waitFor(() => expect(shownPage()).toContain('a.md v1</h1>'), { timeout: 15000 })
    await goBack()
    expect(page.textContent).toContain('在 Mino 里打开着的文档')
  })

  it('copies the shared folders to the phone in the background, fetching only what is missing or changed on the Mac', async () => {
    // a.md and b.md were read before; a.md changed on the Mac since, b.md did not.
    const { api, calls } = fakeApi({ paired: true, modified: { 'a.md': 1_765_500_000, 'b.md': 1_700_000_000 } })
    await api.request('mac-1', 'file', { root: 'root-1', path: 'a.md' })
    await api.request('mac-1', 'file', { root: 'root-1', path: 'b.md' })
    calls.length = 0
    const page = await show(api, 0)
    await vi.waitFor(() => expect(page.querySelector('.computer .reach')?.textContent).toContain('正在保存到手机'), { timeout: 15000 })
    await vi.waitFor(() => expect(page.querySelector('.computer .reach')?.textContent).toBe('已连接'), { timeout: 15000 })
    const files = calls.filter((call) => call.startsWith('file '))
    expect(files).toEqual(['file {"root":"root-1","path":"a.md"}', 'file {"root":"root-1","path":"笔记/c.md"}', 'file {"root":"root-1","path":"笔记/d.md"}'])
    // Every page of every folder was listed, so the whole tree is kept too; images came with the documents.
    expect(calls).toEqual(expect.arrayContaining(['list {"root":"root-1","path":"","offset":0}', 'list {"root":"root-1","path":"","offset":2}', 'list {"root":"root-1","path":"笔记","offset":0}', 'image mac-1 root-1 笔记/d.md pic one.png 笔记/d.md']))
    expect(await api.offlineList()).toHaveLength(4)
  })

  it('stops copying whole folders at half of what the phone keeps', async () => {
    const { readFileSync } = await import('node:fs')
    const { SYNC_BUDGET_BYTES } = await import('../mobile/src/prefetch')
    const limit = /pub const LIMIT_BYTES: u64 = ([\d* ]+);/.exec(readFileSync('mobile/src-tauri/src/offline.rs', 'utf8'))![1]
    expect(SYNC_BUDGET_BYTES * 2).toBe(limit.split('*').reduce((product, factor) => product * Number(factor.trim()), 1))
  })

  it('deletes a file or folder on the computer from the tree or while reading it, and forgets it on the phone', async () => {
    const { api, calls } = fakeApi({ paired: true, canDelete: true })
    const page = await show(api)
    await vi.waitFor(() => expect(button(page, 'Notes')).toBeTruthy())
    await click(button(page, 'Notes'))
    expect(page.textContent).toContain('长按文件或文件夹，可以在电脑上删除。')
    // A long press on a folder asks first, and says the Trash keeps it.
    await act(async () => { button(page, '笔记').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })) })
    expect(page.querySelector('.sheet.confirm')?.textContent).toContain('把文件夹“笔记”和其中的全部文件移到电脑的废纸篓？')
    await click(button(page, '取消'))
    expect(calls.some((call) => call.startsWith('trash'))).toBe(false)
    await act(async () => { button(page, '笔记').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })) })
    await click(page.querySelector<HTMLElement>('.sheet.confirm .danger-fill')!)
    expect(calls).toContain('trash {"root":"root-1","path":"笔记"}')
    expect(names(page)).toEqual(['a.md'])

    // While reading: the bin in the top bar, then back to the tree without it; its copy and recent entry are gone.
    await click(button(page, 'a.md'))
    await vi.waitFor(() => expect(shownPage()).toContain('a.md v1</h1>'), { timeout: 15000 })
    expect(await api.offline('mac-1', 'root-1', 'a.md')).not.toBeNull()
    await click(page.querySelector<HTMLElement>('[aria-label="在电脑上删除"]')!)
    expect(page.querySelector('.sheet.confirm')?.textContent).toContain('把“a.md”移到电脑的废纸篓？')
    await click(page.querySelector<HTMLElement>('.sheet.confirm .danger-fill')!)
    expect(calls).toContain('trash {"root":"root-1","path":"a.md"}')
    await vi.waitFor(() => expect(page.querySelector('.tree')).toBeTruthy())
    expect(names(page)).toEqual([])
    expect(button(page, '加载更多')).toBeTruthy()
    expect(await api.offline('mac-1', 'root-1', 'a.md')).toBeNull()
    expect(recentFiles()).toEqual([])
  })

  it('offers no delete when the computer does not allow it', async () => {
    const { api } = fakeApi({ paired: true })
    const page = await show(api)
    await vi.waitFor(() => expect(button(page, 'Notes')).toBeTruthy())
    await click(button(page, 'Notes'))
    expect(page.textContent).not.toContain('长按文件或文件夹')
    await act(async () => { button(page, 'a.md').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })) })
    expect(page.querySelector('.sheet.confirm')).toBeNull()
    await click(button(page, 'a.md'))
    await vi.waitFor(() => expect(shownPage()).toContain('a.md v1</h1>'), { timeout: 15000 })
    expect(page.querySelector('[aria-label="在电脑上删除"]')).toBeNull()
  })

  it('keeps looking on the home screen: a Mac that turns phone viewing on later shows up with no tap', async () => {
    const { api } = fakeApi()
    let on = false
    const nearby = api.nearby
    api.nearby = async () => on ? nearby() : []
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    try {
      const page = await show(api)
      await vi.waitFor(() => expect(page.textContent).toContain('没有找到其他 Mac'))
      on = true
      await act(async () => { vi.advanceTimersByTime(8000) })
      await vi.waitFor(() => expect(page.textContent).toContain('客厅的 Mac'))
    } finally { vi.useRealTimers() }
  })

  it('pairs at an address typed by hand, and every error code has a sentence', async () => {
    const { api, calls } = fakeApi()
    const page = await show(api)
    await type(page.querySelector<HTMLInputElement>('.manual input[type="text"]')!, '10.0.2.2')
    await type(page.querySelector<HTMLInputElement>('.manual input[type="password"]')!, '书房 1234')
    await click(page.querySelector<HTMLElement>('.manual button[type="submit"]')!)
    expect(calls).toContain('pair 10.0.2.2 书房 1234')
    await vi.waitFor(() => expect(page.querySelector('.computer strong')?.textContent).toBe('书房的 Mac'))
    for (const code of ['UNREACHABLE', 'CERTIFICATE_MISMATCH', 'UNAUTHORIZED', 'WRONG_PASSWORD', 'PASSWORD_NOT_SET', 'UPGRADE_DESKTOP', 'UPGRADE_MOBILE', 'TOO_MANY_REQUESTS', 'INVALID_ADDRESS', 'NOT_FOUND', 'OUT_OF_SCOPE', 'DELETE_NOT_ALLOWED', 'TRASH_FAILED']) {
      expect(messageFor(code, 'zh')).not.toContain(code)
      expect(messageFor(code, 'en')).not.toContain(code)
    }
    expect(messageFor('SOMETHING_NEW', 'zh')).toContain('SOMETHING_NEW')
  })
})
