import { parseGfm } from '../../core/markdown/gfm'

/**
 * Prepares an answer for insertion into the document: images are reduced to their text (the app never
 * loads remote images) and raw HTML tags are dropped, so inserted text cannot change how the document
 * is opened.
 */
export function insertableMarkdown(answer: string): string {
  // Removing a tag can join text into a new image or tag (`<div>![a](u)</div>`), so passes repeat until
  // nothing changes. Each pass removes at least one node, so a handful is enough for any real answer.
  let text = answer
  for (let pass = 0; pass < 8; pass++) {
    const next = insertablePass(text)
    if (next === text) return tidy(text)
    text = next
  }
  // Still changing: neutralize what is left rather than insert it.
  return tidy(text.replaceAll('<', '&lt;').replaceAll('![', '!\\['))
}

function tidy(text: string): string {
  return text.replace(/\n{3,}/g, '\n\n').trim()
}

type MdNode = { type: string; alt?: string | null; identifier?: string; value?: string; position?: { start: { offset?: number }; end: { offset?: number } }; children?: MdNode[] }

/** Alt text written back as Markdown text: characters that could start an image, link or tag are escaped. */
function escapeAlt(alt: string): string {
  return alt.replace(/[\\[\]!<>`]/g, '\\$&')
}

/** Raw HTML reduced to its text: scripts and styles go with their content, comments and tags go. */
function htmlText(html: string): string {
  return html
    .replace(/<(script|style|textarea|title)\b[\s\S]*?<\/\1\s*>/gi, '')
    .replace(/<!--[\s\S]*?(?:-->|$)|<\?[\s\S]*?(?:\?>|$)|<![\s\S]*?(?:>|$)|<\/?[A-Za-z][^>]*(?:>|$)/g, '')
}

/** One pass over the parsed answer: images and image references become their alt text, raw HTML its text. */
function insertablePass(markdown: string): string {
  const tree = parseGfm(markdown) as unknown as MdNode
  const edits: { start: number; end: number; value: string }[] = []
  const imageReferences = new Set<string>()
  const linkReferences = new Set<string>()
  const definitions: MdNode[] = []
  const span = (node: MdNode, value: string) => {
    const start = node.position?.start.offset, end = node.position?.end.offset
    if (start !== undefined && end !== undefined) edits.push({ start, end, value })
  }
  const walk = (node: MdNode) => {
    if (node.type === 'image') span(node, escapeAlt(node.alt ?? ''))
    else if (node.type === 'imageReference') { span(node, escapeAlt(node.alt ?? '')); if (node.identifier) imageReferences.add(node.identifier.toLowerCase()) }
    else if (node.type === 'html') span(node, htmlText(node.value ?? ''))
    else if (node.type === 'linkReference' && node.identifier) linkReferences.add(node.identifier.toLowerCase())
    else if (node.type === 'definition') definitions.push(node)
    for (const child of node.children ?? []) walk(child)
  }
  walk(tree)
  // A definition that only images used would be a dangling remote address in the document.
  for (const definition of definitions) {
    const id = definition.identifier?.toLowerCase()
    if (id && imageReferences.has(id) && !linkReferences.has(id)) span(definition, '')
  }
  let output = markdown
  let limit = Infinity
  for (const edit of edits.sort((a, b) => b.start - a.start)) {
    if (edit.end > limit) continue
    output = output.slice(0, edit.start) + edit.value + output.slice(edit.end)
    limit = edit.start
  }
  return output
}
