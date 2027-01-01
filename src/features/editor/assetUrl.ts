import { isInlineImageData, localHtmlImagePath } from '../../core/markdown/htmlFragments'
import { isWindows } from '../../core/platform'

// WebView2 has no schemes of an app's own; Tauri answers for them under a host name instead.
const prefix = isWindows ? 'http://mino-asset.localhost/' : 'mino-asset://localhost/'

function encodeSegment(segment: string): string {
  // Parentheses and quotes would end or confuse a Markdown link destination.
  return encodeURIComponent(segment).replace(/[()'!*]/g, (char) => `%${char.charCodeAt(0).toString(16).toUpperCase()}`)
}

/**
 * URL the webview loads lazily for an image a granted document names. `..` can't travel in a URL, which folds it
 * away, so a path that starts N folders up is sent as `<key>~N/…` and an absolute one as `<key>~/…`; Rust's
 * `parse_asset_path` reads them back.
 */
export function assetUrl(assetKey: string, relative: string): string {
  let rest = relative
  let lead = assetKey
  if (rest.startsWith('/')) { rest = rest.slice(1); lead = `${assetKey}~` } else {
    let ups = 0
    while (rest.startsWith('../')) { rest = rest.slice(3); ups++ }
    if (ups) lead = `${assetKey}~${ups}`
  }
  return `${prefix}${lead}/${rest.split('/').map(encodeSegment).join('/')}`
}

/**
 * Where a raw HTML `<img src>` may load from, in the editor and in the preview alike: a file beside the document
 * (through the asset scheme) or inline raster data. Null for anything else, and for a document without a grant.
 */
export function htmlImageSource(src: string, assetKey: string): string | null {
  if (isInlineImageData(src)) return src
  const path = assetKey ? localHtmlImagePath(src) : null
  return path === null ? null : assetUrl(assetKey, path)
}

/** The address of an image file opened as a document (T155): its key alone. The revision only makes a changed file a new address. */
export function documentImageUrl(assetKey: string, revision: string): string {
  return `${prefix}${assetKey}?${revision}`
}

export function isAssetUrl(url: string): boolean {
  return url.startsWith(prefix)
}

/** The document-relative path behind an asset URL, or null for any other URL. */
export function relativeFromAssetUrl(url: string): string | null {
  if (!isAssetUrl(url)) return null
  const [first = '', ...parts] = url.slice(prefix.length).split('/')
  if (parts.length === 0) return null
  const marker = first.indexOf('~')
  const ups = marker < 0 ? '' : first.slice(marker + 1)
  const lead = marker < 0 ? '' : ups === '' ? '/' : /^[1-9]\d*$/.test(ups) ? '../'.repeat(Number(ups)) : null
  if (lead === null) return null
  try { return lead + parts.map(decodeURIComponent).join('/') } catch { return null }
}
