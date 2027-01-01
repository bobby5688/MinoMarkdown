import type { Root } from 'mdast'
import remarkGfm from 'remark-gfm'
import { GFM_OPTIONS } from './gfm'
import remarkMath from 'remark-math'
import remarkParse from 'remark-parse'
import remarkStringify from 'remark-stringify'
import { unified } from 'unified'
import { remarkDemoteCurrency } from './math'
import { frontMatterLength } from './frontMatter'
import { VISUAL_SIZE_LIMIT_BYTES } from './format'
export { describeIssues, exceedsVisualLimit, VISUAL_SIZE_LIMIT_BYTES } from './format'

const processor = unified().use(remarkParse).use(remarkGfm, GFM_OPTIONS).use(remarkMath).use(remarkDemoteCurrency).use(remarkStringify)
const parseTree = (markdown: string) => processor.runSync(processor.parse(markdown), markdown) as Root
const supportedNodes = new Set([
  'root', 'paragraph', 'heading', 'text', 'strong', 'emphasis', 'delete',
  'thematicBreak', 'blockquote', 'list', 'listItem', 'code', 'inlineCode',
  'link', 'linkReference', 'image', 'imageReference', 'definition', 'table',
  'tableRow', 'tableCell', 'break', 'html', 'footnoteReference', 'footnoteDefinition',
  'inlineMath', 'math',
])

export type CompatibilityIssue = {
  code: 'INVALID_UTF8' | 'MIXED_NEWLINES' | 'UNCLOSED_FRONT_MATTER' |
    'VISUAL_SIZE_LIMIT' |
    'UNSUPPORTED_NODE' | 'UNKNOWN_EXTENSION' | 'PARSE_FAILED' |
    'SERIALIZE_FAILED' | 'SEMANTIC_CHANGE' | 'FRONT_MATTER_CHANGE' |
    'BOM_CHANGE' | 'NEWLINE_CHANGE' | 'FINAL_NEWLINE_CHANGE' | 'ROUNDTRIP_RISK'
  detail: string
  offset?: number
  line?: number
}

export type DocumentAnalysis = {
  mode: 'visual' | 'source-protected'
  issues: CompatibilityIssue[]
  source: string
  body: string
  frontMatter: string
  bom: boolean
  newline: 'LF' | 'CRLF'
  trailingNewline: boolean
  serialized?: string
  semantics?: unknown
  /** Raw HTML and footnotes the visual editor must return unchanged; checked after it loads. */
  fragments?: string[]
}

function projectNode(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(projectNode)
  if (value !== null && typeof value === 'object') {
    return Object.fromEntries(
      Object.entries(value).filter(([key]) => key !== 'position' && key !== 'data')
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([key, item]) => [key, projectNode(item)]),
    )
  }
  return value
}

/**
 * Text-level extensions. They are matched in the source of text nodes only, so the same characters in code
 * spans, code blocks, link targets or HTML never count.
 */
const textExtensions: readonly [RegExp, string][] = [
  [/\[\[[^\]\n]+\]\]/, 'Wiki link'],
  [/(?:^|\n)[ \t]*::[A-Za-z][\w-]*(?:[[{]|[ \t]*(?:\n|$))/, 'Possible leaf directive'],
  [/(?:^|[^\w:\\]):[A-Za-z][\w-]*[[{]/, 'Possible text directive'],
  [/\^\[/, 'Inline footnote'],
  [/==[^\s=](?:[^=\n]*[^\s=])?==/, 'Highlight'],
]

type NodeLike = { type: string; children?: unknown[]; position?: { start?: { offset?: number } }; value?: string; lang?: string | null; meta?: string | null }

function walk(node: NodeLike, visit: (node: NodeLike) => void): void {
  visit(node)
  for (const child of node.children ?? []) {
    walk(child as NodeLike, visit)
  }
}

function unsupportedIssues(tree: Root, body: string): CompatibilityIssue[] {
  const issues: CompatibilityIssue[] = []
  walk(tree, (node) => {
    if (!supportedNodes.has(node.type)) {
      const offset = node.position?.start?.offset
      const end = (node.position as { end?: { offset?: number } } | undefined)?.end?.offset
      const sourceFragment = offset === undefined || end === undefined ? '' : body.slice(offset, end).slice(0, 120)
      issues.push({ code: 'UNSUPPORTED_NODE', detail: `${node.type}: ${sourceFragment}`, offset })
    }
    if (node.type === 'inlineMath' || node.type === 'math') {
      const start = node.position?.start?.offset
      const end = (node.position as { end?: { offset?: number } } | undefined)?.end?.offset
      const text = start === undefined || end === undefined ? '' : body.slice(start, end)
      // The editor writes `$x$` and a `$$` fence pair; any other spelling would be rewritten on save.
      const canonical = node.type === 'inlineMath' ? !text.startsWith('$$') : !node.meta && text.startsWith('$$\n') && /\n\s*\$\$\s*$/.test(text)
      if (!canonical) issues.push({ code: 'UNKNOWN_EXTENSION', detail: 'Math written in a form the editor would rewrite', offset: start })
    }
    // Crepe saves every `latex` code block as a `$$` formula, which would turn code into math.
    if (node.type === 'code' && node.lang?.toLowerCase() === 'latex') {
      issues.push({ code: 'ROUNDTRIP_RISK', detail: 'LaTeX code fence would be saved as a formula', offset: node.position?.start?.offset })
    }
    // remark treats directives as ordinary text. Reject the recognizable
    // markers rather than silently normalizing away their source.
    if (node.type === 'text') {
      const start = node.position?.start?.offset
      const end = (node.position as { end?: { offset?: number } } | undefined)?.end?.offset
      const text = start === undefined || end === undefined ? node.value ?? '' : body.slice(start, end)
      if (/(?:^|\n)\s*:::[\w-]+/.test(text)) {
        issues.push({ code: 'UNKNOWN_EXTENSION', detail: 'Possible directive syntax', offset: node.position?.start?.offset })
      }
      // Syntax other editors read that CommonMark keeps as text: the editor would escape it on save.
      const extension = textExtensions.find(([pattern]) => pattern.test(text))
      if (extension) issues.push({ code: 'UNKNOWN_EXTENSION', detail: extension[1], offset: start })
    }
  })
  return issues
}

/** The 1-based line of an offset in `text`. */
function lineCounter(text: string): (offset: number) => number {
  const breaks: number[] = []
  for (let at = text.indexOf('\n'); at >= 0; at = text.indexOf('\n', at + 1)) breaks.push(at)
  return (offset) => {
    let low = 0
    let high = breaks.length
    while (low < high) {
      const middle = (low + high) >> 1
      if (breaks[middle] < offset) low = middle + 1
      else high = middle
    }
    return low + 1
  }
}

function splitSource(source: string): Pick<DocumentAnalysis, 'body' | 'frontMatter' | 'bom' | 'newline' | 'trailingNewline' | 'issues'> {
  const issues: CompatibilityIssue[] = []
  const bom = source.startsWith('\uFEFF')
  const withoutBom = bom ? source.slice(1) : source
  const crlfCount = (withoutBom.match(/\r\n/g) ?? []).length
  // Every `\r\n` holds one `\n`; counting this way needs no lookbehind, which the WebKit of macOS 12 cannot parse.
  const loneLfCount = (withoutBom.match(/\n/g) ?? []).length - crlfCount
  const newline = crlfCount > 0 ? 'CRLF' : 'LF'
  const trailingNewline = withoutBom.endsWith('\n')
  if (crlfCount > 0 && loneLfCount > 0 || /\r(?!\n)/.test(withoutBom)) {
    issues.push({ code: 'MIXED_NEWLINES', detail: 'Mixed or bare-CR line endings require source protection' })
  }
  const normalized = withoutBom.replace(/\r\n/g, '\n')
  let frontMatter = ''
  let body = normalized
  const frontMatterEnd = frontMatterLength(normalized)
  if (frontMatterEnd > 0) {
    frontMatter = normalized.slice(0, frontMatterEnd)
    body = normalized.slice(frontMatterEnd)
  } else if (frontMatterEnd < 0) {
    issues.push({ code: 'UNCLOSED_FRONT_MATTER', detail: 'Opening --- has no closing delimiter' })
  }
  return { body, frontMatter, bom, newline, trailingNewline, issues }
}

type FragmentNode = NodeLike & { identifier?: string }

function collectFragments(tree: Root): string[] {
  const fragments: string[] = []
  walk(tree, (node) => {
    const item = node as FragmentNode
    if (item.type === 'html') fragments.push(item.value ?? '')
    if (item.type === 'inlineMath' || item.type === 'math') fragments.push(`${item.type}:${item.value ?? ''}`)
    if (item.type === 'footnoteReference') fragments.push(`ref:${item.identifier}`)
    if (item.type === 'footnoteDefinition') fragments.push(`def:${item.identifier}`)
  })
  return fragments
}

/** Raw HTML and footnote identifiers in document order. */
export function protectedFragments(markdown: string): string[] {
  return collectFragments(parseTree(markdown))
}

export function analyzeMarkdown(bytes: Uint8Array): DocumentAnalysis {
  let source: string
  try {
    source = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes)
  } catch {
    return { mode: 'source-protected', issues: [{ code: 'INVALID_UTF8', detail: 'Input is not valid UTF-8' }], source: '', body: '', frontMatter: '', bom: false, newline: 'LF', trailingNewline: false }
  }

  if (bytes.length > VISUAL_SIZE_LIMIT_BYTES) {
    return {
      mode: 'source-protected',
      issues: [{ code: 'VISUAL_SIZE_LIMIT', detail: 'Document exceeds the visual editor limit' }],
      source, body: source, frontMatter: '', bom: source.startsWith('\uFEFF'),
      newline: source.includes('\r\n') ? 'CRLF' : 'LF', trailingNewline: source.endsWith('\n'),
    }
  }

  const parts = splitSource(source)
  const issues = [...parts.issues]
  let semantics: unknown
  let serialized: string | undefined
  let fragments: string[] | undefined
  try {
    const tree = parseTree(parts.body)
    fragments = collectFragments(tree)
    const frontMatterLines = parts.frontMatter.split('\n').length - 1
    const found = unsupportedIssues(tree, parts.body)
    // One pass over the text for all issues: counting lines up to each offset separately was quadratic (T92).
    const lineOf = found.some((issue) => issue.offset !== undefined) ? lineCounter(parts.body) : null
    issues.push(...found.map((issue) => issue.offset === undefined ? issue : { ...issue, line: lineOf!(issue.offset) + frontMatterLines }))
    if (issues.length === 0) {
      semantics = projectNode(tree)
      const normalized = processor.stringify(tree)
      const reparsed = parseTree(normalized)
      if (JSON.stringify(semantics) !== JSON.stringify(projectNode(reparsed))) {
        issues.push({ code: 'SEMANTIC_CHANGE', detail: 'parse → serialize → parse changed Markdown AST semantics' })
      } else {
        let output = parts.frontMatter + normalized
        if (!parts.trailingNewline && output.endsWith('\n')) output = output.slice(0, -1)
        serialized = (parts.bom ? '\uFEFF' : '') + (parts.newline === 'CRLF' ? output.replace(/\n/g, '\r\n') : output)
      }
    }
  } catch (error) {
    issues.push({ code: 'PARSE_FAILED', detail: error instanceof Error ? error.message : String(error) })
  }
  return { ...parts, mode: issues.length ? 'source-protected' : 'visual', issues, source, serialized, semantics, fragments }
}

export function compareMarkdown(original: Uint8Array, candidate: Uint8Array): CompatibilityIssue[] {
  const before = analyzeMarkdown(original)
  const after = analyzeMarkdown(candidate)
  const issues = [...before.issues, ...after.issues]
  if (before.frontMatter !== after.frontMatter) issues.push({ code: 'FRONT_MATTER_CHANGE', detail: 'Front matter source changed' })
  if (before.bom !== after.bom) issues.push({ code: 'BOM_CHANGE', detail: 'UTF-8 BOM changed' })
  if (before.newline !== after.newline) issues.push({ code: 'NEWLINE_CHANGE', detail: 'Line-ending convention changed' })
  if (before.trailingNewline !== after.trailingNewline) issues.push({ code: 'FINAL_NEWLINE_CHANGE', detail: 'Final newline changed' })
  if (before.semantics && after.semantics && JSON.stringify(before.semantics) !== JSON.stringify(after.semantics)) {
    issues.push({ code: 'SEMANTIC_CHANGE', detail: 'Markdown AST semantics changed' })
  }
  return issues
}
