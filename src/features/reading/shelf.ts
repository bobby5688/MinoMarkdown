import type { StyleId } from './styles'
export type Appearance = { theme: StyleId; size: number; line: 'compact' | 'comfortable' | 'relaxed' }
export type Volume = {
  id: string; name: string; favorite: boolean; finished: boolean; available: boolean
  seconds: number; opened: number; progress: number; appearance: Appearance | null
}

export function activityClock(start: number) {
  let last = start
  let active = start
  let seconds = 0
  return {
    touch(now: number) { active = now },
    tick(now: number, visible: boolean, readingAloud: boolean) {
      const delta = now - last
      last = now
      if (delta > 0 && delta <= 6500 && visible && (now - active <= 60000 || readingAloud)) seconds += delta / 1000
    },
    drain() {
      const amount = Math.floor(seconds)
      seconds -= amount
      return amount
    },
  }
}

export function appearanceFor<T extends { theme: string; editorFontSize: number; editorLineHeight: string }>(settings: T, override?: Appearance | null) {
  return override ? { ...settings, theme: override.theme, editorFontSize: override.size, editorLineHeight: override.line } : settings
}
