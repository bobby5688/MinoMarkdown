export type BaseTextureId = 'paper' | 'xuan' | 'parchment' | 'kraft' | 'mint'
export type TextureId = BaseTextureId | 'peach' | 'linen' | 'moon' | 'cotton'

/**
 * Paper layers from scripts/generate-paper-textures.mjs, by the URL the build gives each file. The app draws
 * them from those files. They used to be inlined as data URIs, which put 1.4 MB of text into the entry bundle
 * and again into the style sheet written at startup, for layers the default style never shows (T98). An
 * export still carries its paper inside the page: it reads the layers of its one style and inlines those.
 */
const files = import.meta.glob<string>('../../assets/paper/*.png', { query: '?url', import: 'default', eager: true })

// Each pair names the PNG and its tile size in CSS pixels. The first five recipes mirror
// textureSpecs in the generator. Tinted stationery mixes those transparent layers without
// shipping extra assets or making older desktop servers supply new files to the phone.
type Layer = readonly [name: string, size: number]
const paperFiber = ['paper-fibers', 1024] as const
const xuanFiber = ['xuan-fibers', 1024] as const
const kraftFiber = ['kraft-fibers', 1024] as const
const bookLines = ['paper-laid', 384] as const
const xuanLines = ['xuan-laid', 432] as const
const parchmentClouds = ['parchment-clouds', 1024] as const
const kraftClouds = ['kraft-clouds', 1024] as const
const bookGrain = ['paper-grain', 256] as const
const xuanGrain = ['xuan-grain', 256] as const
const kraftGrain = ['kraft-grain', 256] as const

const layers: Record<TextureId, Layer[]> = {
  paper: [paperFiber, bookLines, bookGrain],
  xuan: [xuanFiber, xuanLines, xuanGrain],
  parchment: [['parchment-pores', 1024], parchmentClouds, ['parchment-grain', 256]],
  kraft: [kraftFiber, kraftClouds, kraftGrain],
  mint: [['mint-fibers', 1024], ['mint-laid', 384], ['mint-grain', 256]],
  peach: [xuanFiber, xuanGrain],
  linen: [kraftFiber, xuanLines, xuanGrain],
  moon: [paperFiber, xuanLines, xuanGrain],
  cotton: [paperFiber, bookGrain],
}

/** The files of a paper's layers, top layer first. */
export function textureFiles(id: TextureId | null): string[] {
  return id ? (layers[id] ?? []).map(([name]) => files[`../../assets/paper/${name}.png`]).filter(Boolean) : []
}

/**
 * CSS background layers for a paper, top layer first; null for no texture. `source` gives the address to write
 * for a layer's file: an export passes the data URIs it read, and a layer it could not read leaves the page plain.
 */
export function textureBackground(id: TextureId | null, source: (file: string) => string | undefined = (file) => file): { image: string; size: string } | null {
  const list = id ? layers[id] : undefined
  if (!id || !list) return null
  const found = textureFiles(id)
  if (found.length !== list.length) return null
  const urls = found.map(source)
  if (urls.some((url) => !url)) return null
  return {
    image: urls.map((url) => `url("${url}")`).join(', '),
    size: list.map(([, size]) => `${size}px ${size}px`).join(', '),
  }
}
