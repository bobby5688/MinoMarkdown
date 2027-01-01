import { test, expect } from 'vitest'
import { activityClock, appearanceFor } from '../src/features/reading/shelf'

test('count only focused reading, exclude time jumps and duplicate events', () => {
  const clock = activityClock(0)
  for (let i = 1; i <= 70; i++) clock.tick(i * 1000, true, false)
  expect(clock.drain()).toBe(60)
  clock.tick(71000, false, true)
  clock.tick(72000, true, true)
  clock.tick(72000, true, true)
  clock.tick(89000, true, true)
  clock.touch(90000)
  clock.tick(91000, true, false)
  expect(clock.drain()).toBe(3)
  expect(clock.drain()).toBe(0)
})

test('local appearance never updates global settings or another volume', () => {
  const base = { theme: 'system', editorFontSize: 18, editorLineHeight: 'comfortable' }
  expect(appearanceFor(base, { size: 22, line: 'relaxed', theme: 'paper' }).editorFontSize).toBe(22)
  expect(appearanceFor(base, null)).toBe(base)
  expect(base.editorFontSize).toBe(18)
})
