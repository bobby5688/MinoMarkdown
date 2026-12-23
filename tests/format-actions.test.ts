import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { formatMenuCommands, transformMenuActions } from '../src/app/formatActions'

const labels = readFileSync('src-tauri/src/native_menu.rs', 'utf8')
const built = /pub fn format_menu[\s\S]*?\n}\n/.exec(labels)?.[0] ?? ''

describe('native Format menu', () => {
  const ids = [...Object.keys(formatMenuCommands), 'format-link', ...Object.keys(transformMenuActions)]

  it.each(ids)('%s is built and labeled in both languages', (id) => {
    // Built by `format_menu`, for macOS and Windows alike.
    expect(built).toContain(`"${id}"`)
    expect(labels).toContain(`("${id}", true)`)
    expect(labels).toContain(`("${id}", false)`)
  })
})
