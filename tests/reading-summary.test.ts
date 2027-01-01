import { expect, test, vi } from 'vitest'
import { requestNoteSummary, summaryInput } from '../src/features/ai/noteSummary'
import type { Located } from '../src/features/reading/annotations'

test('summaries are opt-in and only send visible excerpts, cancel and retry are independent', async () => {
  const text = summaryInput([{ item: { note: 'secret', quote: 'excerpt' } }] as Located[])
  const client = { chat: vi.fn(() => ({ requestId: '1', done: new Promise<string>(() => {}) })), cancel: vi.fn(async () => {}) }
  const first = new AbortController()
  await expect(requestNoteSummary(client, false, text, first.signal)).rejects.toThrow()
  expect(client.chat).not.toHaveBeenCalled()
  const result = requestNoteSummary(client, true, text, first.signal)
  expect(JSON.stringify(client.chat.mock.calls)).not.toContain('secret')
  expect(text).toBe('excerpt')
  first.abort()
  await expect(result).rejects.toThrow('AI_CANCELLED')
  expect(client.cancel).toHaveBeenCalledWith('1')
  client.chat.mockReturnValueOnce({ requestId: '2', done: Promise.resolve('summary') })
  expect(await requestNoteSummary(client, true, text, new AbortController().signal)).toBe('summary')
})

test('timeout cancels the request', async () => {
  vi.useFakeTimers()
  const client = { chat: () => ({ requestId: '1', done: new Promise<string>(() => {}) }), cancel: vi.fn(async () => {}) }
  const promise = requestNoteSummary(client, true, 'hello', new AbortController().signal)
  vi.advanceTimersByTime(60001)
  await expect(promise).rejects.toThrow('AI_CANCELLED')
  expect(client.cancel).toHaveBeenCalledOnce()
  vi.useRealTimers()
})
