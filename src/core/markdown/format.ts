// The workspace can compose a saved document and describe its format without loading the parser.
import type { PreparedAnalysis, PreparedMarkdown } from './codec'
import type { CompatibilityIssue, DocumentAnalysis } from './compatibility'

// T30: parsing costs seconds per MiB and ProseMirror keeps one DOM node tree for the whole document.
export const VISUAL_SIZE_LIMIT_BYTES = 2 * 1024 * 1024

/** True when `text` encoded as UTF-8 exceeds the visual editing limit. */
export function exceedsVisualLimit(text: string): boolean {
  if (text.length > VISUAL_SIZE_LIMIT_BYTES) return true
  if (text.length * 3 <= VISUAL_SIZE_LIMIT_BYTES) return false
  return new TextEncoder().encode(text).length > VISUAL_SIZE_LIMIT_BYTES
}

const issueText: Record<CompatibilityIssue['code'], string> = {
  INVALID_UTF8: '文件不是有效的 UTF-8',
  MIXED_NEWLINES: '同时包含多种换行符',
  UNCLOSED_FRONT_MATTER: '文件头缺少结束标记',
  VISUAL_SIZE_LIMIT: `超过 ${VISUAL_SIZE_LIMIT_BYTES / 1024 / 1024} MiB 可视化上限`,
  UNSUPPORTED_NODE: '包含暂不支持的语法',
  UNKNOWN_EXTENSION: '包含扩展指令或无法原样保留的公式写法',
  PARSE_FAILED: '无法解析',
  SERIALIZE_FAILED: '可视化保存可能改变内容',
  SEMANTIC_CHANGE: '可视化保存可能改变内容',
  ROUNDTRIP_RISK: '可视化编辑无法原样保留部分内容',
  FRONT_MATTER_CHANGE: '文件头发生变化',
  BOM_CHANGE: '编码标记发生变化',
  NEWLINE_CHANGE: '换行符发生变化',
  FINAL_NEWLINE_CHANGE: '文件末尾换行发生变化',
}

/** Readable reasons for source protection, with the first few locations. */
export function describeIssues(analysis: Pick<DocumentAnalysis, 'issues'>): string {
  const parts = analysis.issues.map((issue) => `${issue.line ? `第 ${issue.line} 行` : ''}${issueText[issue.code]}`)
  const unique = [...new Set(parts)]
  return unique.slice(0, 3).join('、') + (unique.length > 3 ? ` 等 ${unique.length} 处` : '')
}

/**
 * What the editor sees after such a `**`: a thin space, which makes the delimiter a valid closer, then a word
 * joiner, which marks the pair as the app's own so `composeVisualMarkdown` removes it again. A thin space the
 * user typed has no word joiner after it and is kept.
 */
export const STRONG_SPACER = '\u2009\u2060'

/** Takes out the spacers `normalizeAdjacentStrong` put in, so the file keeps the text it had. */
export function removeStrongSpacers(markdown: string): string {
  return markdown.includes(STRONG_SPACER) ? markdown.split(STRONG_SPACER).join('') : markdown
}

export function composeVisualMarkdown(analysis: PreparedAnalysis, editorMarkdown: string): string {
  if (analysis.mode !== 'visual') throw new Error('UNSUPPORTED_SYNTAX')
  let body = removeStrongSpacers(editorMarkdown.replace(/\r\n/g, '\n'))
  if (analysis.trailingNewline && body && !body.endsWith('\n')) body += '\n'
  if (!analysis.trailingNewline && body.endsWith('\n')) body = body.slice(0, -1)
  // Front matter that ended the file has no line break after its closing `---`; a body added later needs one.
  const separator = body && analysis.frontMatter && !analysis.frontMatter.endsWith('\n') ? '\n' : ''
  const normalized = analysis.frontMatter + separator + body
  const withNewlines = analysis.newline === 'CRLF' ? normalized.replace(/\n/g, '\r\n') : normalized
  return (analysis.bom ? '\uFEFF' : '') + withNewlines
}

/** An empty tab has no syntax to analyze. Keep this identical to prepareMarkdown(''). */
export function emptyMarkdown(): PreparedMarkdown {
  return {
    analysis: { mode: 'visual', issues: [], frontMatter: '', bom: false, newline: 'LF', trailingNewline: false, fragments: [] },
    editorMarkdown: '',
  }
}
