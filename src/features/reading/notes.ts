import { colors, type Located } from './annotations'

const english = { title: 'Reading Notes', source: (name: string) => `Source file: ${name}`, summary: 'AI Summary', body: 'Text', lost: 'To Be Relocated',
  section: 'Former section', note: 'My note', colors: { yellow: 'Yellow highlight', green: 'Green highlight', blue: 'Blue highlight', pink: 'Pink highlight' } }
const chinese: typeof english = { title: '阅读笔记', source: (name) => `来源文件《${name}》`, summary: 'AI 摘要', body: '正文', lost: '待重新定位',
  section: '原章节', note: '我的批注', colors: { yellow: `${colors.yellow}划线`, green: `${colors.green}划线`, blue: `${colors.blue}划线`, pink: `${colors.pink}划线` } }

function plain(text: string) {
  return text.replace(/\r\n?/g, '\n').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
    .replace(/[\\*_[\]#!|~`$]/g, char => '\\' + char)
}
const title = (text: string) => plain(text).replace(/\s+/g, ' ').trim()
const lines = (text: string) => plain(text).split('\n').map(line => '> ' + line).join('\n')

export function readingNotes(name: string, rows: Located[], summary = '', language: 'zh-CN' | 'en-US' = 'zh-CN') {
  const words = language === 'en-US' ? english : chinese
  if (!rows.length) return ''
  const chunks = ['# ' + title(name.replace(/\.(md|markdown)$/i, '')) + ` · ${words.title}`, words.source(title(name))]
  if (summary.trim()) chunks.push(`## ${words.summary}`, lines(summary))
  let previous = ''
  for (const { item, match } of rows) {
    const heading = match ? title(match.block.title) || words.body : words.lost
    if (heading !== previous) chunks.push('## ' + heading)
    previous = heading
    if (!match && item.title) chunks.push(`${words.section} · ` + title(item.title))
    chunks.push(lines(item.quote), words.colors[item.color] + ' · ' + new Date(item.created).toISOString().slice(0, 10))
    if (item.note.trim()) chunks.push(`**${words.note}**`, plain(item.note).replace(/^([ \t]*)([-+]|\d+\.) /gm, '$1\\$2 '))
  }
  return chunks.join('\n\n') + '\n'
}
