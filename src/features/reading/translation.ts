import type { AiConfig } from '../ai/client'
import { CONTEXT_BUDGET } from '../ai/prompts'
import type { Passage } from './anchors'

type Section = { title: string; blocks: Passage[] }
export type TranslationRow = {
  index: number
  text: string
  state: 'pending' | 'expired' | 'done' | 'failed' | 'oversized'
  result?: string
}
type Cached = { revision: string; index: number; text: string; result: string }
export type TranslationCache = Map<string, Cached>
type Translate = (text: string, language: string, signal: AbortSignal) => Promise<string>

export function chapters(page: Passage[]) {
  const groups: Section[] = []
  for (const block of page) {
    if (!groups.length || /^H[1-6]$/.test(block.node.tagName)) {
      groups.push({ title: block.title || '正文', blocks: [] })
    }
    groups.at(-1)!.blocks.push(block)
  }
  return groups
}

const excluded = 'pre,code,kbd,samp,svg,math,script,style,button,[hidden],[aria-hidden=true],.katex,.math-inline,.math-display,.mermaid,.mermaid-preview,.mino-toc,.cm-editor'

/** Read only visible prose nodes. Never serialize the DOM, URL attributes or annotation metadata. */
function prose({ node }: Passage) {
  const walker = node.ownerDocument.createTreeWalker(node, 4)
  let text = ''
  for (let part = walker.nextNode(); part; part = walker.nextNode()) {
    const owner = part.parentElement!
    const link = owner.closest('a')
    const target = link?.getAttribute('href')
    text += owner.closest(excluded) || (target && target === link?.textContent?.trim()) ? ' ' : part.nodeValue
  }
  return text.replace(/(?:[a-z][\w+.-]{0,24}:\/\/|mailto:|www\.)\S+/gi, ' ').replace(/\s+/g, ' ').trim()
}

export function translationScope(config: AiConfig, language: string) {
  return JSON.stringify([config.provider, config.baseUrl, config.api, config.model, language])
}

/** One queue belongs to one open document revision, language and provider. Only completed text is reusable. */
export function translationQueue(section: Section, cache: TranslationCache, revision: string, config: AiConfig, language: string) {
  const scope = translationScope(config, language)
  const key = (index: number) => scope + ':' + index
  const byText = new Map<string, Cached>()
  for (const [id, entry] of cache) if (id.startsWith(scope + ':')) byText.set(entry.text, entry)
  const rows = section.blocks.flatMap<TranslationRow>(block => {
    const text = prose(block)
    if (!text) return []
    const previous = cache.get(key(block.index))
    const hit = previous?.text === text ? previous : byText.get(text)
    if (hit) return [{ index: block.index, text, result: hit.result, state: 'done' }]
    const state = text.length > CONTEXT_BUDGET ? 'oversized' : previous ? 'expired' : 'pending'
    return [{ index: block.index, text, state }]
  })
  let active: AbortController | undefined

  function cancel() {
    active?.abort()
    active = undefined
  }

  async function run(translate: Translate, changed: () => void, retry?: number) {
    if (active || !config.enabled || !config.consented) return
    const batch = rows.filter(row => retry === undefined
      ? row.state === 'pending' || row.state === 'expired'
      : row.state === 'failed' && row.index === retry)
    const controller = new AbortController()
    active = controller
    try {
      for (const row of batch) {
        if (controller.signal.aborted) return
        try {
          const result = (await translate(row.text, language, controller.signal)).trim()
          if (controller.signal.aborted) return
          if (!result) throw new Error('EMPTY_TRANSLATION')
          row.result = result
          row.state = 'done'
          const { index, text } = row
          cache.set(key(index), { revision, index, text, result })
          if (cache.size > 2000) cache.delete(cache.keys().next().value!)
        } catch {
          if (controller.signal.aborted) return
          row.state = 'failed'
        }
        changed()
      }
    } finally {
      if (active === controller) active = undefined
    }
  }
  return { rows, run, cancel, get running() { return !!active } }
}
