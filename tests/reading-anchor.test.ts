// @vitest-environment jsdom
import { expect, test } from 'vitest'
import { indexPage, excerpt, locate, selectionMatch, toRange, currentPlace } from '../src/features/reading/anchors'

function page(html: string) {
  const root = document.createElement('article')
  root.innerHTML = html
  return indexPage(root)
}

test('inline positions survive a switch of renderer and inserted paragraphs', () => {
  const original = page('<h1>章</h1><p>甲<strong>乙😀</strong>丙</p>')
  const range = toRange({ block: original[1], start: 1, end: 5 })!
  const saved = excerpt(selectionMatch(original, range)!)
  expect(saved.quote).toBe('乙😀丙')
  const changed = page('<div><h1>章</h1><p>新</p><p>甲乙😀丙</p></div>')
  expect(toRange(locate(changed, saved)!)?.toString()).toBe(saved.quote)
  expect(locate(page('<p>甲</p>'), saved)).toBeNull()
})

test('Crepe menu labels and hidden commands never become paragraphs, speech or translation inputs', () => {
  const blocks = page('<div class="milkdown"><div class="ProseMirror editor"><h1>数学</h1><p>正文</p></div>'
    + '<div hidden><ul><li>Text</li><li>List</li></ul><h3>Advanced</h3><p>Math</p></div></div>')
  expect(blocks.map(block => block.text)).toEqual(['数学', '正文'])
})

test('same headings with identical context do not silently rebind', () => {
  const blocks = page('<h2>A</h2><p>句</p><p>尾</p>'.repeat(2))
  const saved = excerpt({ block: blocks[1], start: 0, end: 1 })
  expect(locate(blocks, saved)).toBeNull()
  expect(JSON.stringify(currentPlace(blocks[0].node, blocks))).not.toContain('句')
})
