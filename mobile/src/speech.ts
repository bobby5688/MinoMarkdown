import { PAUSES, spokenText, splitSentences } from '../../src/core/speech'
export { PAUSES, spokenText, splitSentences }
import { invoke, isTauri } from '@tauri-apps/api/core'

/**
 * Reading aloud (T149): by default with Mino's own voice, a small model run on the phone (`OwnVoice.kt`), else with
 * the phone's text-to-speech engine (`mobile/native/.../Speech.kt`, reached through `reader_speech`). This module turns the page in the reading frame into sentences an engine reads well: what is
 * not prose (code, tables, diagrams, formulas, footnote marks) is left out, addresses and emoji are not spelled
 * out, a long sentence is cut at a comma, and each paragraph, list item and heading ends with a pause of its own
 * while a heading is said a little slower. Each sentence keeps where it lies in the page, to be marked as it is
 * read and followed down the page.
 */

export type SpeechStatus = 'idle' | 'speaking' | 'paused' | 'done' | 'error'
/** `sleepLeft` is how many seconds the sleep timer has left, 0 when none is set. */
export type SpeechState = { status: SpeechStatus; seq: number; index: number; sleepLeft?: number }
export type Voice = { name: string; lang: string; quality: number }
export type SpeechLanguage = 'zh' | 'en'
/** What the engine is given: `pause` is the silence after the sentence, in ms. */
export type Sentence = { text: string; pause: number; slow: boolean }
/** Where a sentence lies in the page: characters `start` to `end` of the prose text of `element`. */
export type Mark = { element: Element; start: number; end: number }
/** The phone's choices: no voice means the engine's best for the document's language. */
export type SpeechSettings = { voice: string | null; rate: number; pitch: number }

/** How far down the top bar reaches over the page: a heading is passed once it reaches the bar's lower edge. */
export const BAR_BOTTOM = 72

type Args = { action: string } & Record<string, unknown>

export type SpeechApi = { call(args: Args): Promise<SpeechState & { voices?: Voice[] }> }

export const tauriSpeechApi: SpeechApi | null = isTauri() ? { call: (args) => invoke('reader_speech', { args }) } : null

/** Elements whose own text is read, one after another. */
const BLOCKS = 'h1, h2, h3, h4, h5, h6, p, li, dt, dd, summary'
/** What is not read at all: code, tables, diagrams, displayed formulas, the contents and the footnotes. */
const SKIPPED = 'pre, table, .mermaid-diagram, .katex-display, .mino-toc, .mino-code, .mino-table-file, section.footnotes, [data-footnotes], figure, .mino-zoom'
/** Inside a sentence: formulas, footnote marks, pictures, the alert's icon. */
const SKIPPED_INLINE = '.katex, sup, img, svg, script, style, button, [aria-hidden="true"]'
const HEADING = /^H[1-6]$/

/** The document's language, from its page: English pages are read in English, everything else in Chinese. */
export function pageLanguage(document: Document): SpeechLanguage {
  return document.documentElement.lang.toLowerCase().startsWith('en') ? 'en' : 'zh'
}

/** The prose text of a block and its text nodes, each with where it starts in that text. */
function proseOf(element: Element): { text: string; nodes: Array<{ node: Text; at: number }> } {
  const view = element.ownerDocument.defaultView!
  const walker = element.ownerDocument.createTreeWalker(element, view.NodeFilter.SHOW_TEXT)
  const nodes: Array<{ node: Text; at: number }> = []
  let text = ''
  for (let node = walker.nextNode() as Text | null; node; node = walker.nextNode() as Text | null) {
    const parent = node.parentElement
    if (!parent || parent.closest(BLOCKS) !== element || parent.closest(`${SKIPPED_INLINE}, ${SKIPPED}`)) continue
    nodes.push({ node, at: text.length })
    text += node.data
  }
  return { text, nodes }
}

/** Every sentence of the page to read, in order, and where each lies. */
export function readablePage(document: Document): { lang: SpeechLanguage; sentences: Sentence[]; marks: Mark[] } {
  const lang = pageLanguage(document)
  const sentences: Sentence[] = []
  const marks: Mark[] = []
  const root = document.querySelector('.mino-doc') ?? document.body
  for (const element of Array.from(root.querySelectorAll(BLOCKS))) {
    if (element.closest(SKIPPED)) continue
    const heading = HEADING.test(element.tagName)
    const { text } = proseOf(element)
    const first = sentences.length
    for (const [start, end] of splitSentences(text)) {
      const said = spokenText(text.slice(start, end), lang)
      if (!said) continue
      sentences.push({ text: said, pause: PAUSES.sentence, slow: heading })
      marks.push({ element, start, end })
    }
    if (sentences.length === first) continue
    // A heading is set apart from what comes before it as well as from what follows.
    if (heading && first > 0) sentences[first - 1].pause = Math.max(sentences[first - 1].pause, PAUSES.beforeHeading)
    sentences[sentences.length - 1].pause = heading ? PAUSES.heading : element.tagName === 'LI' ? PAUSES.item : PAUSES.paragraph
  }
  return { lang, sentences, marks }
}

/** The text range a mark covers, or null when the page has changed under it. */
export function rangeOf(mark: Mark): Range | null {
  if (!mark.element.isConnected) return null
  const { nodes } = proseOf(mark.element)
  // A start lies in the node it begins; an end in the node it closes, so neither falls on an empty edge.
  const place = (offset: number, end: boolean) => {
    for (const { node, at } of nodes) {
      const inside = end ? offset > at && offset <= at + node.length : offset >= at && offset < at + node.length
      if (inside) return { node, offset: offset - at }
    }
    return null
  }
  const from = place(mark.start, false)
  const to = place(mark.end, true)
  if (!from || !to) return null
  const range = mark.element.ownerDocument.createRange()
  range.setStart(from.node, from.offset)
  range.setEnd(to.node, to.offset)
  return range
}

/** The first sentence whose text is still on screen below the top bar, to start reading where the reader is. */
export function firstVisible(marks: Mark[], top: number): number {
  for (let index = 0; index < marks.length; index += 1) {
    const box = rangeOf(marks[index])?.getBoundingClientRect() ?? marks[index].element.getBoundingClientRect()
    if (box.bottom > top) return index
  }
  return 0
}

const HIGHLIGHT = 'mino-speech'

/**
 * Marks the sentence being read in the page: with the CSS highlight API where the WebView has it, which leaves the
 * page's markup alone, or else by a class on its paragraph. Null clears the mark.
 */
export function markSentence(document: Document, mark: Mark | null) {
  const view = document.defaultView as (Window & typeof globalThis) | null
  let style = document.getElementById('mino-speech-style')
  if (!style) {
    style = document.createElement('style')
    style.id = 'mino-speech-style'
    const doc = document.querySelector('.mino-doc') ?? document.body
    const color = view?.getComputedStyle(doc).getPropertyValue('--mark').trim() || 'rgba(255,214,90,.4)'
    style.textContent = `::highlight(${HIGHLIGHT}){background-color:${color}}.mino-speaking{background:${color};border-radius:.25em;box-decoration-break:clone;-webkit-box-decoration-break:clone}`
    document.head.append(style)
  }
  for (const element of Array.from(document.querySelectorAll('.mino-speaking'))) element.classList.remove('mino-speaking')
  const highlights = view && 'Highlight' in view && view.CSS && 'highlights' in view.CSS ? view.CSS.highlights : null
  highlights?.delete(HIGHLIGHT)
  if (!mark) return
  const range = rangeOf(mark)
  if (highlights && range) highlights.set(HIGHLIGHT, new view!.Highlight(range))
  else mark.element.classList.add('mino-speaking')
}

const SETTINGS_KEY = 'mino-reader.speech'
export const RATES = { min: 0.6, max: 2.5, step: 0.1 }
export const PITCHES = { min: 0.8, max: 1.25, step: 0.05 }
/** The sleep timer's choices, in minutes: the reading pauses when it runs out. */
export const SLEEP_MINUTES = [15, 30, 45, 60, 90] as const

/** The timer's time left as the bar shows it: whole minutes, or seconds in the last one. */
export function sleepLabel(seconds: number): string {
  return seconds >= 60 ? `${Math.ceil(seconds / 60)}′` : `${seconds}″`
}

/** Mino Reader's own voice (Matcha zh-en, run on the phone), as the phone lists it among the system's. */
export const OWN_VOICE = 'mino:matcha-zh-en'

/** A touch quicker than the engine's own pace, which most people find slow for reading. */
export const DEFAULT_SETTINGS: SpeechSettings = { voice: null, rate: 1.1, pitch: 1 }

const clamp = (value: unknown, limits: { min: number; max: number }, fallback: number) =>
  typeof value === 'number' && Number.isFinite(value) ? Math.min(limits.max, Math.max(limits.min, Math.round(value * 100) / 100)) : fallback

export function loadSpeechSettings(): SpeechSettings {
  try {
    const stored = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? '{}') as Record<string, unknown>
    return {
      voice: typeof stored.voice === 'string' && stored.voice.length < 200 ? stored.voice : null,
      rate: clamp(stored.rate, RATES, DEFAULT_SETTINGS.rate),
      pitch: clamp(stored.pitch, PITCHES, DEFAULT_SETTINGS.pitch),
    }
  } catch { return { ...DEFAULT_SETTINGS } }
}

export function saveSpeechSettings(settings: SpeechSettings) {
  try { localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings)) } catch { /* private storage full: kept for this run */ }
}

/**
 * A voice's name as a person reads it: Google's are codes like `cmn-cn-x-ccc-local`, so they are numbered within
 * their language and given the quality the engine claims.
 */
export function voiceLabel(voice: Voice, voices: Voice[], lang: SpeechLanguage): string {
  if (voice.name === OWN_VOICE) return lang === 'zh' ? 'Mino 自然声音（中文）' : 'Mino natural voice (Chinese)'
  const same = voices.filter((other) => other.lang === voice.lang)
  const number = same.indexOf(voice) + 1
  const region = regionName(voice.lang, lang)
  const quality = voice.quality >= 400 ? (lang === 'zh' ? '高音质' : 'high quality') : ''
  const name = lang === 'zh' ? `${region} · 声音 ${number}` : `${region} · voice ${number}`
  return quality ? `${name} · ${quality}` : name
}

function regionName(tag: string, lang: SpeechLanguage): string {
  try { return new Intl.DisplayNames([lang === 'zh' ? 'zh-CN' : 'en'], { type: 'language' }).of(tag) ?? tag } catch { return tag }
}
