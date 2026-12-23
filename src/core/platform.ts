/**
 * What differs in the page on Windows (WebView2). Rust has its own checks; this is only for addresses, keys and words.
 * No imports: the app shell, the editor and the analysis worker all use it.
 */
export const isWindows = typeof navigator !== 'undefined' && /Windows NT/.test(navigator.userAgent)

/** ⌘, or Ctrl on Windows: held while clicking a link to follow it. */
export const commandHeld = (event: { metaKey: boolean; ctrlKey: boolean }): boolean => isWindows ? event.ctrlKey : event.metaKey

type Reword = (text: string, english: boolean) => string
/** The interface is written for macOS. `main.tsx` puts `windowsWords.ts` here before the first render on Windows. */
export const wording: { text: Reword; status: Reword } = { text: (text) => text, status: (text) => text }
