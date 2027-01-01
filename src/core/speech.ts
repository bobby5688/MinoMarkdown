type SpeechLanguage = 'zh' | 'en'

/** The silence after a block's last sentence (ms): a heading's is the longest, a list item's the shortest. */
export const PAUSES = { sentence: 0, item: 220, paragraph: 380, beforeHeading: 520, heading: 650 }
/** A sentence longer than this is cut at a comma: the engine's voice flattens over a very long one. */
const LONG_SENTENCE = 110
const SHORTEST_PART = 30

/** Where sentences end in `text`, as `[start, end)` pairs over the whole of it, blank ones left out. */
export function splitSentences(text: string): Array<[number, number]> {
  const ends = /[。！？!?；;…]+[”’」』）)"'\]]*|\.(?=\s|$)[”’"')\]]*|\n+/g
  const pieces: Array<[number, number]> = []
  let start = 0
  for (let found = ends.exec(text); found; found = ends.exec(text)) {
    const end = found.index + found[0].length
    pieces.push([start, end])
    start = end
  }
  if (start < text.length) pieces.push([start, text.length])
  return pieces.flatMap(([from, to]) => cutLong(text, from, to)).flatMap(([from, to]) => {
    // Without the spaces around it, so a mark covers only the words.
    while (from < to && /\s/.test(text[from])) from += 1
    while (to > from && /\s/.test(text[to - 1])) to -= 1
    return to > from ? [[from, to] as [number, number]] : []
  })
}

/** Cuts a long sentence at the last comma (or colon) before the limit, again and again. */
function cutLong(text: string, from: number, to: number): Array<[number, number]> {
  const parts: Array<[number, number]> = []
  while (to - from > LONG_SENTENCE) {
    const window = text.slice(from, from + LONG_SENTENCE)
    let cut = -1
    for (const match of window.matchAll(/[，,、：:]/g)) if (match.index! + 1 >= SHORTEST_PART) cut = match.index! + 1
    if (cut < 0) break
    parts.push([from, from + cut])
    from += cut
  }
  parts.push([from, to])
  return parts
}

/** A date, with a time of day as an ISO timestamp writes it: the seconds and the zone are not worth saying. */
const DATE_TIME = /\b(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?)?\b/g

/**
 * A sentence as the engine should say it, or null when nothing in it is worth saying: addresses become a word,
 * emoji and Markdown marks go, a date is read as a date, a dash or a middle dot is a pause, a range of numbers
 * is read as one.
 */
export function spokenText(text: string, lang: SpeechLanguage): string | null {
  const said = text
    .replace(/\bhttps?:\/\/\S+|\bwww\.\S+/gi, lang === 'zh' ? '链接' : 'link')
    .replace(/[\p{Extended_Pictographic}\u{FE0F}\u{200D}\u{20E3}]/gu, '')
    .replace(DATE_TIME, (_, year: string, month: string, day: string, hour?: string, minute?: string) => lang === 'zh'
      ? `${year}年${Number(month)}月${Number(day)}日${hour ? ` ${Number(hour)}点${minute === '00' ? '' : `${Number(minute)}分`}` : ''}`
      : `${year}-${month}-${day}${hour ? ` ${hour}:${minute}` : ''}`)
    .replace(/\s*[·•｜]\s*/g, lang === 'zh' ? '，' : ', ')
    .replace(/[—–]{1,2}/g, lang === 'zh' ? '，' : ', ')
    .replace(/(\d)\s*[~～]\s*(?=\d)/g, lang === 'zh' ? '$1到' : '$1 to ')
    // Brackets and quotes are not said, and a voice's lexicon skips a word they stick to: （UTC） would be lost.
    .replace(/[（）【】「」『』《》〈〉“”‘’()[\]{}@]/g, ' ')
    // A name run together (OpenClaw, iPhone) is said as its words, which a voice's lexicon knows.
    .replace(/(\p{Ll})(?=\p{Lu})/gu, '$1 ')
    // In Chinese an abbreviation is said letter by letter (AI, API, GPT); said as one word it comes out blurred.
    .replace(/\b[A-Z]{2,5}\b/g, (word) => lang === 'zh' ? word.split('').join(' ') : word)
    .replace(/[*_`#|>]{2,}|^[#>*\-+]+\s+/g, ' ')
    .replace(/[\s ]+/g, ' ')
    .trim()
  return /[\p{L}\p{N}]/u.test(said) ? said : null
}
