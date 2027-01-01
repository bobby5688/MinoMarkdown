// @vitest-environment jsdom
import { createElement, act } from 'react'
import { createRoot } from 'react-dom/client'
import { test, vi, expect } from 'vitest'
import { Bilingual } from '../src/app/components/Bilingual'
import type { DocumentWorkspace } from '../src/app/useDocumentWorkspace'
import { disabledConfig } from '../src/features/ai/client'
import { indexPage } from '../src/features/reading/anchors'
import { queueFor } from '../src/features/reading/speech'
import { trackPosition, type ReaderBridge } from '../src/features/reading/progress'

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true })

test('read-only bilingual panel shares passage indexes, restores scroll and never inserts a response into the source', async () => {
  const container = document.body.appendChild(document.createElement('div'))
  const root = createRoot(container)
  const source = document.body.appendChild(document.createElement('article'))
  const host = document.body.appendChild(document.createElement('div'))
  source.innerHTML = '<h2>测试</h2><p>一段正文。</p><p><a href="file:///secret">链接</a><code>abc</code><span class="katex">x</span></p>'
  const original = source.innerHTML
  source.scrollTop = 234
  const page = indexPage(source)
  const reader: ReaderBridge = {}
  const save = vi.fn()
  const cleanup = trackPosition(source, page, reader, true, async () => null, save, vi.fn())
  const translatePassage = vi.fn(async () => '<img src=x>译文').mockRejectedValueOnce(new Error('AI_NETWORK'))
  const w = {
    settings: { language: 'zh-CN' },
    document: { draftId: 'doc', revision: '1' }, notesHost: { current: host }, reader: { current: reader },
    documentScroller: () => source, ai: { config: { ...disabledConfig, enabled: true, consented: true },
      translations: { current: new Map() }, translatePassage },
  } as unknown as DocumentWorkspace
  const click = (label: string) => act(async () => {
    const found = Array.from(document.querySelectorAll('button')).find(b => b.textContent === label || b.ariaLabel === label)
    expect(found, label).toBeDefined()
    found!.click()
  })
  try {
    await act(async () => root.render(createElement(Bilingual, { w, page })))
    await click('双语对照')
    expect(translatePassage).not.toHaveBeenCalled()
    await click('确认翻译 3 段')
    expect(host.textContent).toContain('失败')
    await click('重试此段')
    expect(translatePassage).toHaveBeenCalledTimes(4)
    expect(host.querySelector('img')).toBeNull()
    expect(host.textContent).toContain('<img src=x>译文')
    const originalLine = queueFor(page).find(line => line.text.includes('一段正文'))
    expect(originalLine?.block).toBe(page[1])
    page[1].node.scrollIntoView = vi.fn()
    await click('一段正文。')
    expect(page[1].node.scrollIntoView).toHaveBeenCalledOnce()
    source.scrollTop = 1000
    source.dispatchEvent(new Event('scroll'))
    await reader.flush!()
    expect(save).not.toHaveBeenCalled()
    await click('关闭双语对照')
    expect(source.scrollTop).toBe(234)
    expect(source.innerHTML).toBe(original)
    expect(host.textContent).toBe('')
    expect(reader.comparing).toBe(false)
    await click('双语对照')
    expect(host.textContent).toContain('确认翻译 0 段')
    await click('关闭双语对照')
    page[1].node.textContent = '修改一段'
    w.document.revision = '2'
    await act(async () => root.render(createElement(Bilingual, { w, page: indexPage(source) })))
    await click('双语对照')
    expect(host.textContent).toContain('已过期')
    const delayed = Promise.withResolvers<string>()
    translatePassage.mockReturnValueOnce(delayed.promise)
    await click('确认翻译 1 段')
    await click('取消翻译')
    await act(async () => delayed.resolve('迟到'))
    expect(host.textContent).not.toContain('迟到')
    expect(translatePassage).toHaveBeenCalledTimes(5)
  } finally {
    await act(async () => root.unmount())
    cleanup()
    container.remove()
    source.remove()
    host.remove()
  }
})
