/** Text written for macOS, as it reads on Windows. Loaded only there, so the entry chunk does not carry it.
 * The two functions have the names of the fields of `wording` (`platform.ts`), which they replace. */
type Words = readonly (readonly [RegExp, string])[]
const words: Words = [
  [/⌘⇧(?=\w)/g, 'Ctrl+Shift+'], [/⌘(?=\w)/g, 'Ctrl+'],
  [/(?:macOS )?钥匙串/g, 'Windows 凭据管理器'], [/(?:macOS )?Keychain/g, 'Windows Credential Manager'],
  [/废纸篓/g, '回收站'], [/Trash/g, 'Recycle Bin'],
  [/Finder/g, '文件资源管理器'], [/“显示简介”/g, '“属性”'],
  [/Mac(?=\W|$)/g, '电脑'], [/macOS/g, 'Windows'],
]
const englishWords: Words = [[/(?:the )?文件资源管理器/g, 'File Explorer'], [/电脑/g, 'computer'], [/Get Info/g, 'Properties']]

/** What Windows does not have yet; the page names these by a code, so that only this file carries the sentences. */
const missing: Record<string, readonly [string, string]> = {
  NO_PRINT: ['Windows 版暂不支持导出 PDF 和打印。可以先导出 HTML，再用浏览器打印或存为 PDF。', 'PDF export and printing are not available on Windows yet. Export HTML, then print it or save it as PDF in a browser.'],
  NO_PHONE: ['Windows 版暂不支持手机查看。', 'Phone viewing is not available on Windows yet.'],
}

/** Fixed text of the interface. */
export function text(value: string, english: boolean): string {
  if (Object.hasOwn(missing, value)) return missing[value][english ? 1 : 0]
  return (english ? [...words, ...englishWords] : words).reduce((result, [from, to]) => result.replace(from, to), value)
}

// A status line may hold the name of a file, so only whole phrases of ours are changed in it.
const phrases = /按 ⌘⇧R|[Pp]ress ⌘⇧R|系统废纸篓|移到废纸篓|(?:Moved to|Moving to the|to the) Trash|(?:从|在) Finder|(?:from|in) Finder|macOS (?:未提供|没有|钥匙串|did not|Keychain)/g
export function status(value: string, english: boolean): string {
  // The code an export to PDF or a print ends with, here or in Rust (`pdf_export.rs`).
  if (value.endsWith('UNSUPPORTED_PLATFORM')) return text('NO_PRINT', english)
  return value.replace(phrases, (phrase) => text(phrase, english))
}
