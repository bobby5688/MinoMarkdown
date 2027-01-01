import { colors, type Located } from './annotations'

function plain(text: string) {
  return text.replace(/\r\n?/g, '\n').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
    .replace(/[\\*_[\]#!|~`$]/g, char => '\\' + char)
}
const title = (text: string) => plain(text).replace(/\s+/g, ' ').trim()
const lines = (text: string) => plain(text).split('\n').map(line => '> ' + line).join('\n')

export function readingNotes(name: string, rows: Located[], summary = '') {
  if (!rows.length) return ''
  const chunks = ['# ' + title(name.replace(/\.(md|markdown)$/i, '')) + ' · 阅读笔记', '来源文件《' + title(name) + '》']
  if (summary.trim()) chunks.push('## AI 摘要', lines(summary))
  let previous = ''
  for (const { item, match } of rows) {
    const heading = match ? title(match.block.title) || '正文' : '待重新定位'
    if (heading !== previous) chunks.push('## ' + heading)
    previous = heading
    if (!match && item.title) chunks.push('原章节 · ' + title(item.title))
    chunks.push(lines(item.quote), colors[item.color] + '划线 · ' + new Date(item.created).toISOString().slice(0, 10))
    if (item.note.trim()) chunks.push('**我的批注**', plain(item.note).replace(/^([ \t]*)([-+]|\d+\.) /gm, '$1\\$2 '))
  }
  return chunks.join('\n\n') + '\n'
}
