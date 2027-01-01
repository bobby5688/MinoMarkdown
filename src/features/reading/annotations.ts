import { excerpt, chosenMatch, toRange, type Excerpt, type Match, type Passage } from './anchors'

export const colors = { yellow: '黄色', green: '绿色', blue: '蓝色', pink: '粉色' }
export type Color = keyof typeof colors
export type Note = Excerpt & { position?: { index: number; start: number; revision: string }; id: string; title: string; color: Color; note: string; created: number }
export type Book = { generation: number; items: Note[]; changed: boolean }

export function newMark(match: Match, color: Color, revision?: string): Note {
  const position = revision ? { index: match.block.index, start: match.start, revision } : undefined
  return { position, ...excerpt(match), title: match.block.title, id: crypto.randomUUID(), created: Date.now(), color, note: '' }
}

export function rebind(item: Note, match: Match, revision?: string): Note {
  const position = revision ? { index: match.block.index, start: match.start, revision } : undefined
  return { ...item, position, ...excerpt(match), title: match.block.title }
}

export function filterRows(rows: Located[], filter: string, query: string) {
  const q = query.trim().toLowerCase()
  return rows.filter(({ item, match }) => (!filter || item.color === filter) &&
    [item.quote, item.note, match?.block.title ?? item.title].some(text => text.toLowerCase().includes(q)))
}

export function paint(key: string, ranges: Range[]) {
  const registry = (window.CSS as unknown as { highlights?: Map<string, unknown> } | undefined)?.highlights
  const HighlightClass = (window as unknown as { Highlight?: new (...ranges: Range[]) => unknown }).Highlight
  if (registry && HighlightClass && ranges.length) registry.set(key, new HighlightClass(...ranges))
  return () => { registry?.delete(key) }
}

export function resolveNotes(page: Passage[], items: Note[], revision?: string) {
  return items.map(item => ({ item, match: chosenMatch(page, item, item.position, revision) })).sort((a, b) =>
    (a.match?.block.index ?? Infinity) - (b.match?.block.index ?? Infinity) ||
    (a.match?.start ?? 0) - (b.match?.start ?? 0) || a.item.created - b.item.created)
}

export type Located = ReturnType<typeof resolveNotes>[number]

export function paintNotes(rows: Located[]) {
  const clear = Object.keys(colors).map(color => {
    const ranges = rows.flatMap(({ item, match }) => item.color === color && match ? toRange(match) ?? [] : [])
    return paint('mino-' + color, ranges)
  })
  return () => clear.forEach(remove => remove())
}
