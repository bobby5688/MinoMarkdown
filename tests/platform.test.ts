import { readFileSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { translate, translateStatus } from '../src/app/i18n'
import { commandHeld, isWindows } from '../src/core/platform'
import { status as platformStatus, text as platformText } from '../src/core/windowsWords'

const agent = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0'
const key = '0123456789abcdef0123456789abcdef'

afterEach(() => { vi.unstubAllGlobals(); vi.resetModules() })

describe('the page on Windows', () => {
  it('is told by the webview, not by the system the tests run on', () => {
    expect(isWindows).toBe(false)
    expect(translate('⌘S', 'zh-CN')).toBe('⌘S')
  })

  it('loads local images from the address WebView2 can reach, and reads it back', async () => {
    vi.stubGlobal('navigator', { userAgent: agent })
    vi.resetModules()
    const { assetUrl, isAssetUrl, relativeFromAssetUrl } = await import('../src/features/editor/assetUrl')
    const url = assetUrl(key, '../图/a b.png')
    expect(url).toBe(`http://mino-asset.localhost/${key}~1/${encodeURIComponent('图')}/a%20b.png`)
    expect(isAssetUrl(url) && !isAssetUrl('http://example.com/a.png')).toBe(true)
    expect(relativeFromAssetUrl(url)).toBe('../图/a b.png')
    // The preview's sanitizer lets that address through and still blocks a remote image.
    const { renderMarkdownPreview } = await import('../src/features/preview/renderMarkdownPreview')
    const html = renderMarkdownPreview('![x](assets/x.png)\n\n![y](http://example.com/y.png)', key)
    expect(html).toContain(`src="http://mino-asset.localhost/${key}/assets/x.png"`)
    expect(html).not.toContain('src="http://example.com')
  })

  it('names Windows keys and places in fixed text', () => {
    const chinese = (text: string) => platformText(text, false)
    const english = (text: string) => platformText(text, true)
    expect(chinese('开始编辑 (⌘⇧R)')).toBe('开始编辑 (Ctrl+Shift+R)')
    expect(chinese('⌘S')).toBe('Ctrl+S')
    expect(chinese('API 密钥保存在 macOS 钥匙串里')).toBe('API 密钥保存在 Windows 凭据管理器里')
    expect(chinese('将“{name}”移到废纸篓？')).toBe('将“{name}”移到回收站？')
    expect(english('A service on this Mac needs none.')).toBe('A service on this computer needs none.')
    expect(english('Have the Finder open .md files; kept in the macOS Keychain, not the Trash')).toBe('Have File Explorer open .md files; kept in the Windows Credential Manager, not the Recycle Bin')
  })

  it('leaves the names of files in a status line alone', () => {
    expect(platformStatus('已打开 macOS Finder 指南.md · 阅读模式，按 ⌘⇧R 开始编辑', false)).toBe('已打开 macOS Finder 指南.md · 阅读模式，按 Ctrl+Shift+R 开始编辑')
    expect(platformStatus('已移到废纸篓：Trash.md', false)).toBe('已移到回收站：Trash.md')
    expect(platformStatus('Moved to Trash: Mac.md', true)).toBe('Moved to Recycle Bin: Mac.md')
  })

  it('says what Windows does not have yet', () => {
    // What `errorText` makes of a code it does not know.
    const failed = '操作失败：UNSUPPORTED_PLATFORM'
    expect(readFileSync('src/app/exportPage.ts', 'utf8')).toContain("'UNSUPPORTED_PLATFORM'")
    expect(readFileSync('src/app/components/RemoteSettings.tsx', 'utf8')).toContain("'NO_PHONE'")
    expect(platformStatus(translateStatus(failed, 'zh-CN'), false)).toMatch(/^Windows 版暂不支持导出 PDF/)
    expect(platformStatus(translateStatus(failed, 'en-US'), true)).toMatch(/^PDF export .* not available on Windows yet/)
    expect(platformText('NO_PHONE', true)).toMatch(/not available on Windows yet/)
  })

  it('follows a link with Ctrl instead of ⌘', async () => {
    const [command, control] = [{ metaKey: true, ctrlKey: false }, { metaKey: false, ctrlKey: true }]
    expect([commandHeld(command), commandHeld(control)]).toEqual([true, false])
    vi.stubGlobal('navigator', { userAgent: agent })
    vi.resetModules()
    const onWindows = await import('../src/core/platform')
    expect([onWindows.commandHeld(command), onWindows.commandHeld(control)]).toEqual([false, true])
  })
})
