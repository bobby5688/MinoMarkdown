import { readdirSync, readFileSync } from 'node:fs'
import { expect, test } from 'vitest'
import { readerText } from '../src/app/readerWords'
import { readingNotes } from '../src/features/reading/notes'
import type { Located } from '../src/features/reading/annotations'

const panels = ['Shelf', 'Reader', 'Notebook', 'NoteExport', 'Bilingual', 'ListenBar'].map((name) => `src/app/components/${name}.tsx`)
const chinese = /[\u4e00-\u9fff]/

test('every text of the reading tools has an English version', () => {
  const t = readerText('en-US')
  const sources = [...panels, 'src/features/reading/player.ts'].map((path) => readFileSync(path, 'utf8')).join('\n')
  // The target languages are written in their own names.
  const literals = [...sources.matchAll(/'([^'\n]*[\u4e00-\u9fff][^'\n]*)'/g)].map((match) => match[1])
    .filter((text) => !['简体中文', '繁體中文', '日本語', '划线'].includes(text))
  expect(literals.length).toBeGreaterThan(80)
  for (const text of [...literals, ...['黄色', '绿色', '蓝色', '粉色'].flatMap((color) => [color, color + '划线'])]) expect(chinese.test(t(text)), text).toBe(false)
  // Nothing is written straight into the markup.
  for (const path of panels) expect(readFileSync(path, 'utf8').match(/(?:>|=")[^<>{}"'`]*[\u4e00-\u9fff]/g), path).toBeNull()
  expect(t('另存 Markdown · {n} 条', { n: 3 })).toBe('Save Markdown · 3')
  expect(readerText('zh-CN')('第 {n} 段', { n: 2 })).toBe('第 2 段')
})

test('exported notes follow the language of the interface', () => {
  const rows = [{ item: { quote: 'quoted', note: 'mine', color: 'yellow', created: 0, title: 'Old' }, match: null }] as unknown as Located[]
  expect(chinese.test(readingNotes('a.md', rows, 'short', 'en-US'))).toBe(false)
  expect(readingNotes('a.md', rows)).toContain('待重新定位')
})

// The dialog plugin replaces `window.confirm` with a function that returns a promise: an `if` takes it for a yes.
test('only askFirst uses window.confirm, and only outside the app', () => {
  const files = readdirSync('src', { recursive: true, encoding: 'utf8' }).filter((name) => /\.tsx?$/.test(name))
  const uses = files.flatMap((name) => readFileSync(`src/${name}`, 'utf8').split('\n').filter((line) => line.includes('window.confirm(')))
  expect(uses).toEqual(['    if (!desktop) return window.confirm(question)'])
})
