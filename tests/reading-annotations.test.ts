// @vitest-environment jsdom
import { test, expect } from 'vitest'
import { indexPage } from '../src/features/reading/anchors'
import { filterRows, newMark, rebind, resolveNotes } from '../src/features/reading/annotations'

test('an explicit selection resolves identical context only in its original version', () => {
  document.body.innerHTML = '<p>same</p>'.repeat(4)
  const page = indexPage(document.body)
  const mark = newMark({ block: page[1], start: 0, end: 4 }, 'yellow', 'v1')
  expect(resolveNotes(page, [mark], 'v1')[0].match?.block.index).toBe(1)
  expect(resolveNotes(page, [mark], 'v2')[0].match).toBeNull()
})

test('chapters sort by position, changes preserve original, cancelled rebind is harmless', () => {
  const root = document.createElement('div')
  root.innerHTML = '<h1>甲</h1><p>one</p><p>two</p>'
  const page = indexPage(root)
  const note = { ...newMark({ block: page[1], start: 0, end: 3 }, 'blue'), note: 'Review' }
  const second = newMark({ block: page[2], start: 0, end: 3 }, 'green')
  const rows = resolveNotes(page, [second, note])
  expect(rows[0].item).toBe(note)
  expect(filterRows(rows, 'blue', 'review')).toEqual([rows[0]])
  expect(filterRows(rows, 'green', 'review')).toEqual([])
  const updated = rebind(note, { block: page[2], start: 1, end: 3 })
  expect(updated).toMatchObject({ id: note.id, note: 'Review', quote: 'wo' })
  expect(note.quote).toBe('one')
  expect(resolveNotes(page.slice(2), [note])[0].match).toBeNull()
})
