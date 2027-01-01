// @vitest-environment jsdom
import { expect, test, vi } from 'vitest'
import { disabledConfig } from '../src/features/ai/client'
import { indexPage } from '../src/features/reading/anchors'
import { chapters, translationQueue, type TranslationCache } from '../src/features/reading/translation'

const config = { ...disabledConfig, consented: true, enabled: true }
function sections(html: string) {
  const root = document.createElement('article')
  root.innerHTML = html
  return chapters(indexPage(root))
}

test('only the selected chapter and visible prose are sent in order after confirmation', async () => {
  const groups = sections('<p>intro</p><h2>A</h2><p data-note="private">文 <em>字</em> <code>secret</code> <a href="file:///private">label</a><span class="katex">secret</span></p>'
    + '<pre><code>hidden</code></pre><p><a href="/private">/private</a></p><p>https://example.com</p><p><math>private</math></p><h2>A</h2><p>other</p>')
  expect(groups.map(g => g.title)).toEqual(['正文', 'A', 'A'])
  const session = translationQueue(groups[1], new Map(), '1', config, 'English')
  const send = vi.fn(async (text: string) => text)
  expect(session.rows.map(r => r.text)).toEqual(['A', '文 字 label'])
  expect(send).not.toHaveBeenCalled()
  await session.run(send, vi.fn())
  expect(send.mock.calls.map(([s]) => s)).toEqual(['A', '文 字 label'])
})

test('retry only the failed passage and later only the revised text, scoped by model and language', async () => {
  const cache: TranslationCache = new Map()
  const [part] = sections('<h1>标题</h1><p>第一句</p><p>第二句</p>')
  const first = translationQueue(part, cache, '1', config, 'English')
  const send = vi.fn(async (text: string) => 'translated ' + text)
  send.mockRejectedValueOnce(new Error())
  await first.run(send, vi.fn())
  expect(first.rows.map(r => r.state)).toEqual(['failed', 'done', 'done'])
  await first.run(send, vi.fn(), 0)
  const [updated] = sections('<h1>标题</h1><p>改动</p><p>第二句</p>')
  const next = translationQueue(updated, cache, '2', config, 'English')
  expect(next.rows.map(r => r.state)).toEqual(['done', 'expired', 'done'])
  await next.run(send, vi.fn())
  expect(send.mock.calls.map(([s]) => s)).toEqual(['标题', '第一句', '第二句', '标题', '改动'])
  for (const fresh of [translationQueue(updated, cache, '2', config, '中文'),
    translationQueue(updated, cache, '2', { ...config, model: 'other' }, 'English'),
    translationQueue(updated, new Map(), '2', config, 'English')]) {
    expect(fresh.rows.every(r => r.state === 'pending')).toBe(true)
  }
})

test('cancel stops the serial queue and discards late replies even after a new version succeeds', async () => {
  const [part] = sections('<p>alpha</p><p>beta</p>')
  const cache: TranslationCache = new Map()
  const old = translationQueue(part, cache, '1', config, '中文')
  const pending = Promise.withResolvers<string>()
  const send = vi.fn((_text: string, _language: string, _signal: AbortSignal) => pending.promise)
  const changed = vi.fn()
  const wait = old.run(send, changed)
  await old.run(send, changed)
  expect(send).toHaveBeenCalledTimes(1)
  old.cancel()
  expect(send.mock.calls[0][2].aborted).toBe(true)
  const next = translationQueue(part, cache, '2', config, '中文')
  await next.run(async () => '新', changed)
  pending.resolve('旧')
  await wait
  expect(send).toHaveBeenCalledTimes(1)
  expect(changed).toHaveBeenCalledTimes(2)
  expect([...cache.values()].map(v => [v.revision, v.result])).toEqual([['2', '新'], ['2', '新']])
})

test('disabled, unconsented or oversized text never triggers requests', async () => {
  const [part] = sections('<p>hello</p><p>' + 'a'.repeat(32001) + '</p>')
  const send = vi.fn(async () => 'ok')
  for (const denied of [{ ...config, enabled: false }, { ...config, consented: false }]) {
    await translationQueue(part, new Map(), '1', denied, '中文').run(send, vi.fn())
  }
  expect(send).not.toHaveBeenCalled()
  const next = translationQueue(part, new Map(), '1', config, '中文')
  await next.run(send, vi.fn())
  expect(send).toHaveBeenCalledTimes(1)
  expect(next.rows[1].state).toBe('oversized')
})
