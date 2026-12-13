import { useEffect, useState } from 'react'
import { defaultReadingSettings, type ReadingSettings } from '../../src/app/readingSettings'
import { MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE } from '../../src/app/textZoom'
import { isLayout } from '../../src/features/reading/layouts'
import { migrateStyleId, readingStyle } from '../../src/features/reading/styles'

/**
 * How the phone reads (T145): the computer's reading settings, from `info`, with what was changed on the phone in the
 * “阿” panel on top. Only the style, day and night, the layout, the size, the line spacing and the alignment are the phone's own; the rest (fonts,
 * code colors, diagrams) is always the computer's.
 */
export type PhoneLook = Partial<Pick<ReadingSettings, 'theme' | 'dayTheme' | 'nightTheme' | 'layout' | 'editorFontSize' | 'editorLineHeight' | 'textAlign'>>

const LOOK_KEY = 'mino-reader-look'

/** Keeps the fields of a stored or received look that are valid, and drops the rest. */
export function validLook(value: unknown): PhoneLook {
  const look: PhoneLook = {}
  if (typeof value !== 'object' || value === null) return look
  const { theme, dayTheme, nightTheme, layout, editorFontSize, editorLineHeight, textAlign } = value as Record<string, unknown>
  const current = (id: unknown) => typeof id === 'string' ? migrateStyleId(id) : null
  const selected = theme === 'system' ? theme : current(theme)
  const day = current(dayTheme), night = current(nightTheme)
  if (selected) look.theme = selected
  if (day && !readingStyle(day).dark) look.dayTheme = day
  if (night && readingStyle(night).dark) look.nightTheme = night
  if (isLayout(layout)) look.layout = layout
  if (typeof editorFontSize === 'number' && Number.isInteger(editorFontSize) && editorFontSize >= MIN_EDITOR_FONT_SIZE && editorFontSize <= MAX_EDITOR_FONT_SIZE) look.editorFontSize = editorFontSize
  if (editorLineHeight === 'compact' || editorLineHeight === 'comfortable' || editorLineHeight === 'relaxed') look.editorLineHeight = editorLineHeight
  if (textAlign === 'left' || textAlign === 'justify') look.textAlign = textAlign
  return look
}

/**
 * The settings a page is drawn with. The computer's values were checked by its `settings.rs`; a field of a type the
 * phone does not expect (a newer computer's) keeps the default instead.
 */
export function readingSettingsFor(computer: Record<string, unknown>, look: PhoneLook): ReadingSettings {
  const settings: Record<string, unknown> = { ...defaultReadingSettings }
  for (const [key, value] of Object.entries(computer)) {
    if (key in defaultReadingSettings && typeof value === typeof settings[key] && value !== null) settings[key] = value
  }
  return { ...(settings as ReadingSettings), ...look }
}

function storedLook(): PhoneLook {
  try { return validLook(JSON.parse(window.localStorage.getItem(LOOK_KEY) ?? '{}')) } catch { return {} }
}

/** The phone's own look and whether the system is dark now; changes are kept for the next start. */
export function usePhoneLook() {
  const [look, setLook] = useState<PhoneLook>(storedLook)
  const [systemDark, setSystemDark] = useState(() => window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false)
  useEffect(() => {
    const query = window.matchMedia?.('(prefers-color-scheme: dark)')
    const changed = () => setSystemDark(query.matches)
    query?.addEventListener('change', changed)
    return () => query?.removeEventListener('change', changed)
  }, [])
  function change(next: PhoneLook | null) {
    const kept = next === null ? {} : validLook({ ...look, ...next })
    setLook(kept)
    try { window.localStorage.setItem(LOOK_KEY, JSON.stringify(kept)) } catch { /* the look lasts until the app closes */ }
  }
  return { look, systemDark, change }
}
