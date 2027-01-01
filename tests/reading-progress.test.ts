// @vitest-environment jsdom
import { expect, test, vi } from 'vitest'
import { indexPage, type Place } from '../src/features/reading/anchors'
import { trackPosition, type ReaderBridge } from '../src/features/reading/progress'

test('user scrolling cancels slow restore and final scroll is flushed on close', async () => {
  vi.useFakeTimers()
  const root = document.createElement('article')
  root.innerHTML = '<p>甲</p>'
  Object.defineProperty(root, 'scrollHeight', { value: 1000 })
  const saved = { offset: 0.8 } as Place
  const save = vi.fn(async () => {})
  const bridge: ReaderBridge = {}
  const close = trackPosition(root, indexPage(root), bridge, false, async () => saved, save, vi.fn())
  root.scrollTop = 111
  root.dispatchEvent(new Event('scroll'))
  await vi.advanceTimersByTimeAsync(500)
  expect(root.scrollTop).toBe(111)
  expect(save).not.toHaveBeenCalled()
  close()
  await bridge.flush?.()
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ offset: 0.111 }))
  vi.useRealTimers()
})

test('old tab cannot jump after disposal and session wins over stored progress', async () => {
  const root = document.createElement('div')
  root.innerHTML = '<p>one</p>'
  Object.defineProperty(root, 'scrollHeight', { value: 1000 })
  const bridge: ReaderBridge = {}
  const load = vi.fn(async () => ({ offset: 0.6 }) as Place)
  const write = vi.fn(async () => {})
  const attach = (session: boolean) => trackPosition(root, indexPage(root), bridge, session, load, write, vi.fn())
  attach(false)()
  const close = attach(true)
  await Promise.resolve()
  expect(root.scrollTop).toBe(0)
  expect(load).toHaveBeenCalledTimes(1)
  close()
  const stop = attach(false)
  await Promise.resolve()
  expect(root.scrollTop).toBe(600)
  bridge.reset?.()
  await bridge.flush?.()
  expect(write).toHaveBeenCalledWith(expect.objectContaining({ offset: 0 }))
  stop()
})
