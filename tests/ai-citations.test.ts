// @vitest-environment jsdom
import { expect, test } from 'vitest'
import { citedNumbers, citedSource } from '../src/features/ai/citations'
import { sourcePlan } from '../src/features/ai/sources'
import { indexPage } from '../src/features/reading/anchors'

test('citations only use rendered prose, never links, code, attributes or handlers', () => {
  expect(citedNumbers('<p>[1] [1] [5]</p><pre>[2]</pre><code>[3]</code><a href="file:///x">[4]</a><button>[6]</button>')).toEqual([1, 5])
})

test('only the same revision and intact visible paragraph can be reached', () => {
  document.body.innerHTML = '<p>one</p>'
  const source = { page: indexPage(document.body), revision: 'a' }
  const plan = sourcePlan(source)
  plan.mark('one', 50)
  expect(citedSource(plan.refs, 1, source)?.index).toBe(0)
  expect(citedSource(plan.refs, 2, source)).toBeNull()
  expect(citedSource(plan.refs, 1, { ...source, revision: 'b' })).toBeNull()
  document.body.innerHTML = '<p>one</p>'
  expect(citedSource(plan.refs, 1, source)).toBeNull()
})
