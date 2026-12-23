/**
 * An image on a line of its own can be resized in the editor, and Markdown has no place for the size: it is written
 * at the end of the description, `![Description|0.50](a.png)`. Alone (`![0.50](a.png)`) it is how the editor's image
 * block writes it, and how Mino did for every image, so files hold `1.00` that says nothing.
 */
const scaled = /^(?:([^]*)\|)?(\d+\.\d\d)$/

export function splitImageScale(alt: string): { text: string; scale: number } {
  const found = scaled.exec(alt)
  const scale = Number(found?.[2])
  return scale ? { text: found![1] ?? '', scale } : { text: alt, scale: 1 }
}

/** The description to write for an image read with `alt` and shown at `scale` now; as it was unless it was resized. */
export function withImageScale(alt: string, scale: number): string {
  const { text, scale: before } = splitImageScale(alt)
  const now = scale.toFixed(2)
  if (now === before.toFixed(2)) return alt
  return now === '1.00' ? text : text ? `${text}|${now}` : now
}
