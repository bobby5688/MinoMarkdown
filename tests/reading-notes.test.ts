// @vitest-environment jsdom
import { test, expect } from 'vitest'
import { indexPage } from '../src/features/reading/anchors'
import { newMark, resolveNotes } from '../src/features/reading/annotations'
import { readingNotes } from '../src/features/reading/notes'

test('plain Markdown preserves multiline quotes, no private ids or active images and HTML', () => {
  const root = document.createElement('article')
  root.innerHTML = '<h1>A</h1><h2>B</h2><p>test</p>'
  const page = indexPage(root)
  const note = { ...newMark({ block: page[2], start: 0, end: 4 }, 'yellow'), note: '![a](https://example.org) <img>' }
  const rows = resolveNotes(page, [note, { ...note, quote: 'missing\nsecond' }])
  const out = readingNotes('read.md', rows)
  for (const text of ['## A / B', '## 待重新定位', '> missing\n> second', '**我的批注**']) expect(out).toContain(text)
  for (const text of ['![a]', '<img>', note.id, 'AI 摘要']) expect(out).not.toContain(text)
  expect(readingNotes('read.md', [])).toBe('')
})
