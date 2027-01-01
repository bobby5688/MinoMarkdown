// @vitest-environment jsdom
import { test, expect } from 'vitest'
import { mkdtempSync, writeFileSync, readFileSync, renameSync, statSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { indexPage, currentPlace, restorePlace } from '../src/features/reading/anchors'
import { newMark, resolveNotes, rebind, filterRows } from '../src/features/reading/annotations'
import { readingNotes } from '../src/features/reading/notes'
import { previewHead, opensForQuickReading } from '../src/features/document/largeDocument'

test('offline synthetic reading session through rename, restart, rebind and export', () => {
  const dir = mkdtempSync(join(tmpdir(), 'mino-offline-'))
  try {
    const file = join(dir, '测试.md')
    const next = join(dir, '新名称.md')
    const text = '# 课题\n\n' + '长文内容\n\n'.repeat(40000) + '最后一段😀'
    writeFileSync(file, text)
    const before = statSync(file).mtimeMs
    expect(opensForQuickReading(text, true)).toBe(true)
    expect(previewHead(text)).not.toContain('最后')
    const root = document.createElement('div')
    root.innerHTML = '<h1>课题</h1><p>最后一段😀</p>'
    const first = indexPage(root)
    const mark = { ...newMark({ block: first[1], start: 0, end: 6 }, 'yellow'), color: 'green' as const, note: '问题一' }
    const place = currentPlace(root, first)!
    const state = JSON.stringify({ mark, place })
    renameSync(file, next)
    const restored = JSON.parse(state)
    restorePlace(root, first, restored.place)
    root.innerHTML = '<h1>课题</h1><p>最后一段😀</p><p>末尾</p>'.repeat(2)
    const page = indexPage(root)
    const rows = resolveNotes(page, [restored.mark])
    expect(rows[0].match).toBeNull()
    expect(readingNotes('新名称.md', rows)).toContain('待重新定位')
    const rebound = rebind(mark, { block: page[2], start: 0, end: 2 })
    const output = join(dir, '笔记.md')
    writeFileSync(output, readingNotes('新名称.md', filterRows(resolveNotes(page, [rebound]), 'green', '问题')))
    expect(readFileSync(output, 'utf8')).toContain('问题一')
    expect(readFileSync(next, 'utf8')).toBe(text)
    expect(statSync(next).mtimeMs).toBe(before)
  } finally { rmSync(dir, { recursive: true, force: true }) }
})
