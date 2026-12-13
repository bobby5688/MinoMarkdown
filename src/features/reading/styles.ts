import { mix } from './color'
import type { TextureId } from './textures'

/**
 * Reading styles are data. The app, the source-protected preview, HTML export and print all build their
 * CSS from these records (see `css.ts`), so a style looks the same everywhere.
 *
 * Since T61 the window around the page is a quiet gray desk with the page as a rounded card on it. Since T108
 * that gray takes a light tint of the paper (`CHROME_TINT`), so a warm paper sits in a warm window instead of a
 * cool one; the page and the accent still carry the style's color, and the chrome's text stays neutral.
 */
export type { TextureId }
export type StyleGroup = 'plain' | 'paper' | 'night'
/** The Chinese font a style recommends; see `fonts.ts` for the faces behind each. */
export type StyleFont = 'song' | 'kai' | 'kaishu' | 'hei'
export type CodeTheme = 'light' | 'warm' | 'deep' | 'night'

export type UiColors = { sidebar: string; chrome: string; raised: string; line: string; hover: string; selected: string; accent: string; accentInk: string; danger: string }

export type ReadingStyleSource = {
  id: StyleId
  name: string
  group: StyleGroup
  dark: boolean
  paper: string
  text: string
  secondary: string
  /** The style's one accent: links, first- and second-level headings, and the selected state of controls. */
  link: string
  texture: TextureId | null
  font: StyleFont
  codeTheme: CodeTheme
  /** Large opening quote mark on block quotes. */
  quoteMark?: boolean
  /** Centered first-level headings and an ornament instead of a plain rule. */
  ornament?: boolean
  /** Darkened page edges and corners, kept off the text area; scaled by the texture strength. */
  aging?: boolean
  /**
   * Colors of their own for heading levels and bold text (T123), for a style whose look is several quiet hues
   * rather than one accent. Each must read at 4.5:1 on the paper.
   */
  levels?: Partial<Record<'h1' | 'h2' | 'h3' | 'h4' | 'strong', string>>
  /** Overrides for derived colors when the derivation does not suit a style. */
  overrides?: Partial<Omit<ReadingStyle, keyof ReadingStyleSource | 'ui'>> & { ui?: Partial<UiColors> }
}

export type ReadingStyle = ReadingStyleSource & {
  /** Third-level headings and below, and table headers: the body ink, a little stronger. */
  heading: string
  /** First- and second-level headings. */
  title: string
  muted: string
  codeInk: string
  codeBg: string
  quoteLine: string
  rule: string
  tableLine: string
  tableRule: string
  selection: string
  desk: string
  edge: string
  shadow: string
  imageMat: 'mat' | 'line'
  ui: UiColors
}

export const styleIds = ['white', 'mist', 'contrast', 'clay', 'paper', 'xuan', 'parchment', 'kraft', 'mint', 'peach', 'linen', 'moon', 'cotton', 'charcoal', 'dark', 'dusk'] as const
export type StyleId = (typeof styleIds)[number]
/** `system` follows the macOS appearance and picks the day or night style. */
export type ThemeId = StyleId | 'system'
export const themeIds: readonly ThemeId[] = ['system', ...styleIds]

/**
 * Retired IDs stay in their original day or night group, including for saved system preferences. `settings.rs`
 * holds the same table, so a settings file written by an older version keeps a matching look.
 */
export const legacyStyleIds: Readonly<Record<string, StyleId>> = {
  light: 'white', blueprint: 'white', newsprint: 'mist', eink: 'mist', butter: 'paper', amber: 'paper', graphite: 'dark', ink: 'charcoal', black: 'charcoal',
  gray: 'charcoal', slate: 'dark', pine: 'charcoal', midnight: 'dark', wisteria: 'cotton',
}

const stationery = { group: 'paper', dark: false, font: 'kai', codeTheme: 'light' } as const

const sources: ReadingStyleSource[] = [
  { id: 'white', name: '白', group: 'plain', dark: false, paper: '#ffffff', text: '#2a2d33', secondary: '#666c76', link: '#1a6fc4', texture: null, font: 'hei', codeTheme: 'light' },
  { id: 'mist', name: '灰白', group: 'plain', dark: false, paper: '#ebecee', text: '#26282c', secondary: '#575b63', link: '#3d5570', texture: null, font: 'song', codeTheme: 'light', overrides: { desk: '#dcdde1', edge: '#d3d4d8' } },
  // T123: text and links at 7:1 or more, for tired eyes and bright rooms (after Legible's AAA values).
  { id: 'contrast', name: '高对比', group: 'plain', dark: false, paper: '#ffffff', text: '#24272c', secondary: '#3f4852', link: '#0052a2', texture: null, font: 'hei', codeTheme: 'light', overrides: { quoteLine: '#747e89', rule: '#9aa2ab', tableLine: '#b5bcc4' } },
  // T123: a warm white with one terracotta accent, quiet like a well-made notebook.
  { id: 'clay', name: '陶土', group: 'plain', dark: false, paper: '#faf9f5', text: '#26241f', secondary: '#5a5852', link: '#9c4a2b', texture: null, font: 'song', codeTheme: 'warm', overrides: { quoteLine: '#d9a58f' } },
  { id: 'paper', name: '书页', group: 'paper', dark: false, paper: '#f6efe0', text: '#2e261d', secondary: '#6a5b4a', link: '#8a4a24', texture: 'paper', font: 'song', codeTheme: 'warm', quoteMark: true },
  { id: 'xuan', name: '宣纸', group: 'paper', dark: false, paper: '#f5f3ea', text: '#211f1b', secondary: '#5f5850', link: '#a8382a', texture: 'xuan', font: 'kai', codeTheme: 'warm', quoteMark: true, ornament: true },
  { id: 'parchment', name: '羊皮卷', group: 'paper', dark: false, paper: '#ead6a8', text: '#3b2a17', secondary: '#5e4829', link: '#6f3410', texture: 'parchment', font: 'song', codeTheme: 'warm', quoteMark: true, ornament: true, aging: true },
  { id: 'kraft', name: '牛皮纸', group: 'paper', dark: false, paper: '#d3b790', text: '#2a1c0f', secondary: '#49361f', link: '#5c210b', texture: 'kraft', font: 'kaishu', codeTheme: 'deep' },
  // Keep the paper close to neutral. Its fibres distinguish the sheets, with a little ink colour in links and titles.
  { ...stationery, id: 'mint', name: '竹青', paper: '#f1f2e9', text: '#30332d', secondary: '#595e53', link: '#435a49', texture: 'mint', overrides: { quoteLine: '#adb5a3' } },
  { ...stationery, id: 'peach', name: '桃笺', paper: '#f8f0eb', text: '#39312e', secondary: '#685953', link: '#744e49', texture: 'peach', codeTheme: 'warm', quoteMark: true },
  { ...stationery, id: 'linen', name: '亚麻', paper: '#eeeae0', text: '#34312b', secondary: '#615c51', link: '#62533c', texture: 'linen', codeTheme: 'warm' },
  { ...stationery, id: 'moon', name: '月白', paper: '#eff2f3', text: '#2c3235', secondary: '#535e63', link: '#465a64', texture: 'moon' },
  { ...stationery, id: 'cotton', name: '棉纸', paper: '#faf9f5', text: '#33332f', secondary: '#5e5e58', link: '#4d514e', texture: 'cotton', quoteMark: true },
  { id: 'charcoal', name: '夜樱', group: 'night', dark: true, paper: '#1f191c', text: '#dfd5d4', secondary: '#b9a6a8', link: '#e6aba9', texture: null, font: 'kai', codeTheme: 'night', overrides: { desk: '#161214' } },
  { id: 'dark', name: '靛夜', group: 'night', dark: true, paper: '#202226', text: '#d1d2d4', secondary: '#a3a7ad', link: '#bcc7d4', texture: null, font: 'kai', codeTheme: 'night', overrides: { desk: '#18191c' } },
  { id: 'dusk', name: '暖灰', group: 'night', dark: true, paper: '#2e2a26', text: '#dad3c9', secondary: '#a89e91', link: '#e2b17c', texture: null, font: 'song', codeTheme: 'night' },
]

/** §4.3 (v0.4): two gray chrome palettes, light and dark, which each style tints toward its paper. */
const lightUi = { desk: '#f2f3f5', sidebar: '#f7f8fa', chrome: '#fbfbfc', raised: '#eceef1', line: '#e2e4e8', hover: '#eceef1' }
const darkUi = { desk: '#1c1c1e', sidebar: '#202022', chrome: '#232325', raised: '#303033', line: '#343437', hover: '#2c2c2f' }

/** How far the window's grays lean toward the paper (T108): enough to match a warm or green page, not to compete with it. */
export const CHROME_TINT = 0.3
const tinted = (gray: string, source: ReadingStyleSource) => mix(gray, source.paper, CHROME_TINT)

function deriveUi(source: ReadingStyleSource): UiColors {
  const base = source.dark ? darkUi : lightUi
  const raised = tinted(base.raised, source)
  return {
    sidebar: tinted(base.sidebar, source), chrome: tinted(base.chrome, source), raised, line: tinted(base.line, source), hover: tinted(base.hover, source),
    selected: mix(raised, source.link, source.dark ? 0.2 : 0.12),
    accent: source.link,
    accentInk: source.dark ? '#16171a' : '#ffffff',
    danger: source.dark ? '#e59a8c' : '#a43737',
  }
}

function derive(source: ReadingStyleSource): ReadingStyle {
  const dark = source.dark
  const ink = mix(source.text, source.paper, 0.5)
  const { ui, ...overrides } = source.overrides ?? {}
  const style: ReadingStyle = {
    ...source,
    heading: dark ? mix(source.text, '#ffffff', 0.14) : mix(source.text, '#000000', 0.25),
    title: source.link,
    muted: mix(source.secondary, source.paper, 0.22),
    codeInk: source.link,
    codeBg: dark ? mix(source.paper, '#ffffff', 0.06) : mix(source.paper, '#000000', 0.04),
    quoteLine: mix(source.text, source.paper, 0.72),
    rule: mix(source.text, source.paper, 0.8),
    tableLine: mix(source.text, source.paper, 0.84),
    tableRule: mix(source.text, source.paper, 0.4),
    selection: mix(source.link, source.paper, dark ? 0.62 : 0.78),
    desk: tinted(dark ? darkUi.desk : lightUi.desk, source),
    edge: dark ? mix(source.paper, '#ffffff', 0.07) : mix(source.paper, source.text, 0.08),
    shadow: dark ? '0 1px 2px #0006, 0 12px 32px #0005' : `0 1px 2px ${ink}14, 0 10px 30px ${ink}1c`,
    imageMat: source.group === 'paper' ? 'mat' : 'line',
    ui: { ...deriveUi(source), ...ui },
  }
  return { ...style, ...overrides }
}

export const readingStyles: readonly ReadingStyle[] = sources.map(derive)
const byId = new Map(readingStyles.map((style) => [style.id, style]))

/** The current ID for a style ID of any version, or null for an unknown one. */
export function migrateStyleId(id: string): StyleId | null {
  if (byId.has(id as StyleId)) return id as StyleId
  return Object.hasOwn(legacyStyleIds, id) ? legacyStyleIds[id] : null
}

export function readingStyle(id: string): ReadingStyle {
  return byId.get(migrateStyleId(id) ?? 'white')!
}

export function isStyleId(id: string): id is StyleId {
  return byId.has(id as StyleId)
}

export const dayStyleIds = styleIds.filter((id) => !readingStyle(id).dark)
export const nightStyleIds = styleIds.filter((id) => readingStyle(id).dark)

/** The style in effect: `system` resolves to the day or night choice by the macOS appearance. */
export function resolveStyleId(theme: string, dayTheme: string, nightTheme: string, systemDark: boolean): StyleId {
  const id = theme === 'system' ? (systemDark ? nightTheme : dayTheme) : theme
  return migrateStyleId(id) ?? (systemDark ? 'dark' : 'white')
}
