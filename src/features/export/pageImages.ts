import type { HtmlImageFile } from '../../core/markdown/htmlImagePaths'

type DiskImage = { url: string; relative: string }

/**
 * The files an exported page shows, in the two lists Rust reads them by: images that must be there, and those that
 * give way to their alt text. A Markdown export copies only PNG, JPEG, GIF and WebP; a page also shows SVG files and
 * the images of raw HTML. Used by a window's export and by `mino export` (T152).
 */
export function pageImageFiles(diskAssets: readonly DiskImage[], htmlImages: readonly HtmlImageFile[]): { diskAssets: DiskImage[]; pageImages: DiskImage[] } {
  const isSvg = (asset: DiskImage) => /\.svg$/i.test(asset.relative)
  const pageImages = diskAssets.filter(isSvg)
  const raster = diskAssets.filter((asset) => !isSvg(asset))
  const known = new Set(raster.map((asset) => asset.url))
  for (const file of htmlImages) {
    if (!known.has(file.url)) { known.add(file.url); pageImages.push(file) }
  }
  return { diskAssets: raster, pageImages }
}
