// @vitest-environment jsdom
import { test, expect, vi } from 'vitest'
import { indexPage, toRange } from '../src/features/reading/anchors'
import { queueFor, firstLine, sleepTimer } from '../src/features/reading/speech'

test('speech starts at selected sentence, skips code, diagram and inline math without shifting the range', () => {
  document.body.innerHTML = '<h1>标题</h1><p>你好。<code>secret</code> Welcome!</p><pre>code</pre><div class="mermaid-preview"><p>graph</p></div><p><span class="katex">math</span>结尾。</p>'
  const page = indexPage(document.body)
  const queue = queueFor(page)
  expect(queue.map(l => l.text)).toEqual(['标题', '你好。', 'Welcome!', '结尾。'])
  expect(firstLine(queue, page[1], 10)).toBe(2)
  expect(toRange(queue[2])?.toString()).toBe('Welcome!')
  expect(queueFor([])).toEqual([])
})

test('unbroken text stays below IPC limit and cannot split an emoji', () => {
  document.body.innerHTML = '<p>' + 'a'.repeat(1499) + '😀' + '中'.repeat(8000) + '</p>'
  const lines = queueFor(indexPage(document.body))
  expect(lines[0].end).toBe(1499)
  expect(lines.every(l => l.text.length <= 1500)).toBe(true)
})

test('rescheduling and cancelling sleep leave one active timer at most', () => {
  vi.useFakeTimers()
  const stop = vi.fn()
  const set = sleepTimer(stop)
  set(1)
  set(2)
  vi.advanceTimersByTime(61000)
  expect(stop).not.toHaveBeenCalled()
  vi.advanceTimersByTime(60000)
  expect(stop).toHaveBeenCalledOnce()
  set(1)
  set(0)
  vi.advanceTimersByTime(61000)
  expect(stop).toHaveBeenCalledOnce()
  vi.useRealTimers()
})
