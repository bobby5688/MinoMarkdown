import { test, expect, vi } from 'vitest'
import { player } from '../src/features/reading/player'
import type { Line } from '../src/features/reading/speech'

test('stale completion cannot advance a replaced sentence, pause in a gap, disposal cancels timers', () => {
  vi.useFakeTimers()
  const change = vi.fn()
  const send = vi.fn(async (_id: string, _action: string) => {})
  const p = player([{ pause: 100 }, { pause: 200 }] as Line[], send, change)
  p.play(0)
  const first = send.mock.calls[0][0]
  p.play(0)
  const session = send.mock.calls[1][0]
  p.event({ session: first, status: 'done' })
  vi.advanceTimersByTime(500)
  expect(send).toHaveBeenCalledTimes(2)
  p.event({ session, status: 'done' })
  p.toggle()
  vi.advanceTimersByTime(500)
  expect(change).toHaveBeenLastCalledWith({ mode: 'paused', index: 0 })
  p.toggle()
  expect(change).toHaveBeenLastCalledWith({ mode: 'playing', index: 1 })
  p.stop()
  p.event({ session, status: 'done' })
  vi.runAllTimers()
  expect(change).toHaveBeenLastCalledWith(expect.objectContaining({ mode: 'idle' }))
  vi.useRealTimers()
})

test('two windows cannot take over an active voice', async () => {
  const change = vi.fn()
  const p = player([{} as Line], async () => { throw Error('SPEECH_BUSY') }, change)
  p.play(0)
  await Promise.resolve()
  expect(change).toHaveBeenLastCalledWith(expect.objectContaining({ mode: 'idle', error: '另一窗口正在朗读' }))
})
