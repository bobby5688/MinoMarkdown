// @vitest-environment jsdom
import { test, expect } from 'vitest'
import { bodyMenu } from '../src/app/contextMenu'
import { indexPage, selectionMatch, toRange } from '../src/features/reading/anchors'
import { newMark, paintNotes, resolveNotes } from '../src/features/reading/annotations'

test('saved Markdown reading selection alone exposes annotation actions', () => {
  const context = { kind: 'markdown', view: 'visual', saved: true, link: null, ai: false, folders: false, editable: false, annotate: true, selection: true } as const
  expect(JSON.stringify(bodyMenu(context))).toContain('mark-note')
  for (const x of [{ editable: true }, { saved: false }, { selection: false }, { annotate: false }]) {
    expect(JSON.stringify(bodyMenu({ ...context, ...x }))).not.toContain('mark-note')
  }
})

test('cross-block and code selections are rejected, overlapping highlights leave HTML unchanged', () => {
  const root = document.createElement('div')
  root.innerHTML = '<p>first</p><pre><code>ignored</code></pre><p>last</p>'
  const html = root.innerHTML
  const page = indexPage(root)
  expect(page).toHaveLength(2)
  const range = toRange({ block: page[0], start: 1, end: 4 })!
  const note = newMark(selectionMatch(page, range)!, 'pink')
  range.setEnd(page[1].node, 0)
  expect(selectionMatch(page, range)).toBeNull()
  const clear = paintNotes(resolveNotes(page, [note, { ...note, color: 'blue' }]))
  clear()
  expect(root.innerHTML).toBe(html)
})
