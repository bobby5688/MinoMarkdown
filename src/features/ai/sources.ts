import type { Passage } from '../reading/anchors'
import type { ChatMessage } from './prompts'

export type ReadingSource = { revision: string; page: Passage[] }
export type Citation = { number: number; index: number; digest: string; section: string; revision: string }
export type References = Citation[]

/** One map per exchange. Match only unique, complete visible paragraphs in the final, bounded input. */
export function sourcePlan(source?: ReadingSource) {
  const refs: References = []
  const lookup = new Map<string, Passage | null>()
  for (const block of source?.page ?? []) {
    const text = block.text.trim().replace(/\s+/g, ' ')
    lookup.set(text, lookup.has(text) ? null : block)
  }
  function number(block: Passage) {
    refs.push({ number: refs.length + 1, index: block.index, digest: block.digest, section: block.section, revision: source!.revision })
    return '[' + refs.length + '] '
  }
  function mark(text: string, limit: number, selection = false) {
    if (!source || !text || text.length + 4 > limit) return text
    if (selection) {
      const matches = source.page.filter(p => p.text.includes(text))
      return matches.length === 1 ? number(matches[0]) + text : text
    }
    let space = limit - text.length
    let fence = ''
    return text.split(/(\r?\n\s*\r?\n)/).map(part => {
      if (!part.trim() || space < 4) return part
      const inside = !!fence
      for (const line of part.split('\n')) {
        const marker = /^ {0,3}(`{3,}|~{3,})/.exec(line)?.[1]
        if (marker) fence = !fence ? marker : marker.startsWith(fence) ? '' : fence
      }
      if (inside || fence) return part
      const visible = part.trim().replace(/^#{1,6}\s+/, '').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
        .replace(/(\*\*|__|`)(.+?)\1/g, '$2').replace(/\s+/g, ' ')
      const block = lookup.get(visible)
      if (!block || String(refs.length + 1).length + 3 > space) return part
      const prefix = number(block)
      space -= prefix.length
      return prefix + part
    }).join('')
  }
  function instruct(messages: ChatMessage[]) {
    if (refs.length) messages[0].content += '\nCite the numbered source paragraphs from this request with [1], [2], etc. Keep those numbers in summaries. Do not invent references.'
    return messages
  }
  return { refs, mark, instruct }
}
