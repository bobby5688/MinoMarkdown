import type { Citation, References, ReadingSource } from './sources'

/** Read only rendered text nodes. The model can never provide a URL, handler or DOM id for the buttons. */
export function citedNumbers(html: string) {
  const content = document.createElement('template')
  content.innerHTML = html
  const ids = new Set<number>()
  const nodes = document.createTreeWalker(content.content, 4)
  for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
    if (node.parentElement?.closest('a,code,pre,button,script,style,svg,math')) continue
    for (const match of (node.textContent ?? '').matchAll(/\[([1-9][0-9]{0,5})\]/g)) ids.add(Number(match[1]))
  }
  return [...ids].slice(0, 64)
}

export function citedSource(refs: References, n: number, source: ReadingSource): Citation | null {
  const ref = refs.find(item => item.number === n)
  if (!ref || ref.revision !== source.revision) return null
  const paragraph = source.page[ref.index]
  return paragraph && paragraph.digest === ref.digest && paragraph.section === ref.section &&
    paragraph.node.isConnected && paragraph.node.textContent === paragraph.text ? ref : null
}
