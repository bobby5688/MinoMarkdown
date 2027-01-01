// @vitest-environment jsdom
import { expect, test } from 'vitest'
import { sourcePlan } from '../src/features/ai/sources'
import { indexPage } from '../src/features/reading/anchors'
import { CONTEXT_BUDGET, documentContext, summaryParts } from '../src/features/ai/prompts'

test('only unique paragraphs within the budget are registered for this turn', () => {
  const root = document.createElement('article')
  root.innerHTML = '<h1>A</h1><p>正文</p><p>重复</p><p>重复</p><p>未发送</p>'
  const source = { page: indexPage(root), revision: 'local-version' }
  const a = sourcePlan(source)
  const b = sourcePlan(source)
  const context = documentContext('# A\n\n正文\n\n重复\n\n' + 'x'.repeat(40000) + '\n\n未发送\n\n' + 'y'.repeat(20000), CONTEXT_BUDGET - 1600)
  const marked = a.mark(context.text, CONTEXT_BUDGET)
  expect(marked.length).toBeLessThanOrEqual(CONTEXT_BUDGET)
  expect(marked).not.toContain('local-version')
  expect(a.refs.map(r => r.index)).toEqual([0, 1])
  expect(b.refs).toHaveLength(0)
  expect(b.mark('正文', 100, true)).toBe('[1] 正文')
  expect(b.mark('重复', 100, true)).toBe('重复')
  expect(b.mark('# A', 3)).toBe('# A')
  expect(b.refs).toHaveLength(1)
})

test('multi-part requests number continuously and stay within each budget', () => {
  const root = document.createElement('article')
  root.innerHTML = '<p>one</p><p>two</p>'
  const plan = sourcePlan({ page: indexPage(root), revision: 'r' })
  const parts = summaryParts('one\n\ntwo', 5, 2)
  const marked = parts.parts.map(part => plan.mark(part, 10))
  expect(marked).toEqual(['[1] one', '[2] two'])
  expect(plan.refs.map(r => r.number)).toEqual([1, 2])
})
