import { analyzeMarkdown, type DocumentAnalysis } from './compatibility'
import { normalizeAdjacentStrong } from './cjkEmphasis'

/** What the app keeps of an analysis. The copies of the document and its syntax tree are dropped: they are large, the caller already holds the text, and nothing reads them afterwards (T92). */
export type PreparedAnalysis = Omit<DocumentAnalysis, 'source' | 'body' | 'serialized' | 'semantics'>

export type PreparedMarkdown = {
  analysis: PreparedAnalysis
  editorMarkdown: string
}

export function prepareMarkdown(source: string): PreparedMarkdown {
  const { source: _source, body, serialized: _serialized, semantics: _semantics, ...analysis } = analyzeMarkdown(new TextEncoder().encode(source))
  return { analysis, editorMarkdown: analysis.mode === 'visual' ? normalizeAdjacentStrong(body) : source }
}

export { composeVisualMarkdown } from './format'
