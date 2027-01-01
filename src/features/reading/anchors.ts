/** Offsets are UTF-16, as in DOM Range. Never serialize DOM nodes or heading text with progress. */
export type Anchor = { digest: string; section: string; before: string; after: string }
export type Passage = Anchor & { text: string; title: string; node: HTMLElement; index: number }
export type Excerpt = Anchor & { quote: string; left: string; right: string }
export type Match = { block: Passage; start: number; end: number }
export type Place = Anchor & { offset: number; within: number }

function digest(text: string) {
  let h = 2166136261
  let b = 5381
  for (let i = 0; i < text.length; i++) {
    h = Math.imul(h ^ text.charCodeAt(i), 16777619)
    b = Math.imul(b, 33) ^ text.charCodeAt(i)
  }
  return (h >>> 0).toString(16).padStart(8, '0') + (b >>> 0).toString(16).padStart(8, '0')
}

export function indexPage(root: HTMLElement): Passage[] {
  const sections: string[] = []
  const result: Passage[] = []
  // Crepe also mounts its hidden insertion menu and toolbars inside the scroller.
  const content = root.querySelector<HTMLElement>('.milkdown > .ProseMirror') ?? root
  for (const node of content.querySelectorAll<HTMLElement>('p,h1,h2,h3,h4,h5,h6,li,th,td')) {
    if (node.closest('pre,svg,figure,.katex,.mermaid,.mermaid-preview,.cm-editor,.milkdown-code-block,[aria-hidden=true]')) continue
    if (node.matches('li,td,th') && node.querySelector('p,li')) continue
    const text = node.textContent ?? ''
    if (!text.trim()) continue
    if (/^H[1-6]$/.test(node.tagName)) {
      sections.length = Number(node.tagName[1]) - 1
      sections.push(text.trim())
    }
    const title = sections.filter(Boolean).join(' / ')
    const hash = digest(text)
    const previous = result.at(-1)
    if (previous) previous.after = hash
    result.push({ node, index: result.length, text, title, digest: hash, section: digest(title),
      before: previous?.digest ?? '', after: '' })
  }
  return result
}

function anchor({ digest, section, before, after }: Anchor): Anchor {
  return { digest, section, before, after }
}

export function excerpt({ block, start, end }: Match): Excerpt {
  return { ...anchor(block), quote: block.text.slice(start, end),
    left: block.text.slice(Math.max(0, start - 32), start), right: block.text.slice(end, end + 32) }
}

/** An explicit user choice can disambiguate identical paragraphs only for that exact file revision. */
export function chosenMatch(page: Passage[], saved: Excerpt, position?: { index: number; start: number; revision: string }, revision?: string): Match | null {
  if (position && position.revision === revision) {
    const block = page[position.index]
    const start = position.start
    const end = start + saved.quote.length
    if (block && block.digest === saved.digest && block.section === saved.section && block.text.slice(start, end) === saved.quote) return { block, start, end }
  }
  return locate(page, saved)
}

export function locate(page: Passage[], saved: Excerpt): Match | null {
  if (!saved.quote) return null
  let best: Match | null = null
  let highest = -1
  for (const block of page) {
    const text = block.text
    for (let start = text.indexOf(saved.quote); start >= 0; start = text.indexOf(saved.quote, start + 1)) {
      const end = start + saved.quote.length
      const score = Number(saved.digest === block.digest) * 4 + Number(saved.section === block.section) * 2
        + Number(!!saved.before && saved.before === block.before) + Number(!!saved.after && saved.after === block.after)
        + Number(text.slice(Math.max(0, start - 32), start) === saved.left)
        + Number(text.slice(end, end + 32) === saved.right)
      if (score > highest) { best = { block, start, end }; highest = score }
      else if (score === highest) best = null
    }
  }
  return best
}

export function selectionMatch(page: Passage[], range: Range): Match | null {
  if (range.collapsed) return null
  const block = page.find(p => p.node.contains(range.startContainer) && p.node.contains(range.endContainer))
  if (!block || block.node.querySelector('svg,.katex,.mermaid') || block.node.textContent !== block.text) return null
  const prefix = range.cloneRange()
  prefix.selectNodeContents(block.node)
  prefix.setEnd(range.startContainer, range.startOffset)
  const start = prefix.toString().length
  const text = range.toString()
  if (!text.trim() || text.length > 4096) return null
  return { block, start, end: start + text.length }
}

export function toRange({ block, start, end }: Match) {
  const doc = block.node.ownerDocument
  const walker = doc.createTreeWalker(block.node, 4)
  const range = doc.createRange()
  let offset = 0
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const next = offset + (n.nodeValue?.length ?? 0)
    if (start >= offset && start < next) range.setStart(n, start - offset)
    if (end <= next) { range.setEnd(n, end - offset); return range }
    offset = next
  }
  return null
}

export function visibleBlock(root: HTMLElement, page: Passage[]) {
  const edge = root.getBoundingClientRect().top
  let low = 0
  let high = page.length
  while (low < high) {
    const mid = (low + high) >>> 1
    if (page[mid].node.getBoundingClientRect().bottom <= edge) low = mid + 1
    else high = mid
  }
  return page[Math.min(low, page.length - 1)]
}

export function currentPlace(root: HTMLElement, page: Passage[]): Place | null {
  const block = visibleBlock(root, page)
  if (!block) return null
  const box = block.node.getBoundingClientRect()
  const within = (root.getBoundingClientRect().top - box.top) / Math.max(1, box.height)
  const offset = root.scrollTop / Math.max(1, root.scrollHeight - root.clientHeight)
  return { ...anchor(block), within: Math.max(0, Math.min(1, within)), offset: Math.max(0, Math.min(1, offset)) }
}

export function restorePlace(root: HTMLElement, page: Passage[], saved: Place) {
  const matches = page.filter(p => p.digest === saved.digest && p.section === saved.section)
  const candidates = matches.length === 1 ? matches : matches.filter(p => p.before === saved.before && p.after === saved.after)
  if (candidates.length !== 1 || !saved.offset) root.scrollTop = (root.scrollHeight - root.clientHeight) * saved.offset
  else {
    const box = candidates[0].node.getBoundingClientRect()
    root.scrollTop += box.top - root.getBoundingClientRect().top + box.height * saved.within
  }
}
