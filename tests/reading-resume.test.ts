// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { test, vi, expect } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { indexPage, type Place } from '../src/features/reading/anchors'
import type { ReaderBridge } from '../src/features/reading/progress'
import type { DocumentWorkspace } from '../src/app/useDocumentWorkspace'
import Reader from '../src/app/components/Reader'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('../src/app/components/ListenBar', () => ({ ListenBar: () => null }))
vi.mock('../src/app/components/Notebook', () => ({ Notebook: () => null }))
Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true })

test('restoring waits for book typography and tab switching keeps the full paragraph beyond the initial preview', async () => {
  const container = document.body.appendChild(document.createElement('div'))
  const root = createRoot(container)
  const source = document.body.appendChild(document.createElement('article'))
  source.innerHTML = '<p>第一段</p><p>第 4312 段</p>'
  const blocks = indexPage(source)
  const ready = Promise.withResolvers<void>()
  const volume = Promise.withResolvers<unknown>()
  const fonts = Object.getOwnPropertyDescriptor(document, 'fonts')
  Object.defineProperty(document, 'fonts', { configurable: true, value: { ready: ready.promise } })
  vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => { f(1); return 1 })
  const stored: Place = { ...blocks[1], offset: 0.8, within: 0 }
  let height = 300
  Object.defineProperty(source, 'scrollHeight', { get: () => height + 500 })
  blocks[0].node.getBoundingClientRect = () => ({ bottom: height - source.scrollTop }) as DOMRect
  blocks[1].node.getBoundingClientRect = () => ({ top: height - source.scrollTop, height: 55 }) as DOMRect
  const readingPlaces = new Map<number, Place>()
  const reader: ReaderBridge = {}
  const load = vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'visit_book') return volume.promise
    if (command === 'reading_position') return stored
  })
  const workspace = { desktop: true, reader: { current: reader }, readingPlaces: { current: readingPlaces },
    document: { id: 1, token: 'token', revision: 'rev' }, ai: { available: false },
    documentScroller: () => source, hasSessionScroll: () => readingPlaces.has(1), setVolume: vi.fn(),
    settings: { language: 'zh-CN' },
  } as unknown as DocumentWorkspace
  const render = () => act(async () => root.render(createElement(Reader, { workspace })))
  try {
    await render()
    expect(load.mock.calls.map(([name]) => name)).toEqual(['visit_book'])
    await act(async () => volume.resolve({}))
    expect(source.scrollTop).toBe(0)
    height = 300000
    await act(async () => ready.resolve())
    expect(source.scrollTop).toBe(300000)
    source.dispatchEvent(new Event('scroll'))
    expect(readingPlaces.get(1)?.digest).toEqual(blocks[1].digest)
    await act(async () => root.render(null))
    height = 410000
    source.scrollTop = 0
    await render()
    expect(source.scrollTop).toBe(410000)
    expect(load.mock.calls.filter(([name]) => name === 'reading_position')).toHaveLength(1)
  } finally {
    await act(async () => root.unmount())
    vi.unstubAllGlobals()
    if (fonts) Object.defineProperty(document, 'fonts', fonts)
    else Reflect.deleteProperty(document, 'fonts')
    container.remove()
    source.remove()
  }
})
