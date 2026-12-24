// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { readFileSync } from 'node:fs'
import { afterEach, describe, expect, it } from 'vitest'
import ImageView, { type ImageHandle } from '../src/features/image/ImageView'
import { documentImageUrl } from '../src/features/editor/assetUrl'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root | null = null
afterEach(() => { act(() => root?.unmount()); root = null; document.body.replaceChildren() })

/** jsdom lays nothing out: the stage and the picture are given the boxes a window would give them. */
function box(element: Element, width: number, height: number, scaled: () => number = () => 1) {
  element.getBoundingClientRect = () => ({ left: 0, top: 0, width: width * scaled(), height: height * scaled(), right: width, bottom: height, x: 0, y: 0, toJSON: () => ({}) })
}

async function open(natural: { width: number; height: number } | null, english = false) {
  const container = document.createElement('div')
  document.body.append(container)
  root = createRoot(container)
  let handle: ImageHandle | null = null
  await act(async () => { root!.render(createElement(ImageView, { src: 'mino-asset://localhost/key?r1', name: '照片.png', englishText: english, register: (next) => { handle = next } })) })
  const stage = container.querySelector<HTMLElement>('.image-view')!
  const content = container.querySelector<HTMLElement>('.image-view-content')!
  const image = container.querySelector('img')!
  const zoom = () => Number(/scale\(([\d.]+)\)/.exec(content.style.transform)?.[1] ?? 1)
  box(stage, 848, 648)
  if (natural) {
    Object.defineProperties(image, { naturalWidth: { value: natural.width }, naturalHeight: { value: natural.height } })
    box(image, natural.width, natural.height, zoom)
    await act(async () => { image.dispatchEvent(new Event('load')) })
  }
  return { container, stage, content, image, zoom, handle: () => handle! }
}

describe('an image file opened as a document (T156)', () => {
  it('loads the picture as an image and nothing else, by the key of its grant', () => {
    expect(documentImageUrl('abc123', 'rev')).toBe('mino-asset://localhost/abc123?rev')
    const view = readFileSync('src/features/image/ImageView.tsx', 'utf8')
    expect(view).not.toMatch(/dangerouslySetInnerHTML|<object|<iframe|<embed|fetch\(/)
  })

  it('fits a large picture to the window and shows its size', async () => {
    const { container, stage, zoom, image } = await open({ width: 1600, height: 1200 })
    expect(image.getAttribute('src')).toBe('mino-asset://localhost/key?r1')
    expect(stage.dataset.phase).toBe('ready')
    // 800 × 600 is what a window of 848 × 648 leaves inside its margins.
    expect(zoom()).toBe(0.5)
    expect(container.querySelector('.image-bar-size')?.textContent).toBe('1600 × 1200')
    expect(container.querySelector('.image-bar-zoom')?.textContent).toBe('50%')
  })

  it('never enlarges a small picture when it opens', async () => {
    const { zoom, container } = await open({ width: 96, height: 64 })
    expect(zoom()).toBe(1)
    expect(container.querySelector('.image-bar-zoom')?.textContent).toBe('100%')
  })

  it('zooms from the menu and the bar, and finds the fit and actual size again', async () => {
    const { container, stage, zoom, handle } = await open({ width: 1600, height: 1200 })
    await act(async () => { handle().zoom('zoom-in') })
    expect(zoom()).toBeCloseTo(0.625)
    await act(async () => { handle().zoom('zoom-out'); handle().zoom('zoom-out') })
    expect(zoom()).toBeCloseTo(0.4)
    await act(async () => { handle().zoom('zoom-reset') })
    expect(zoom()).toBe(0.5)
    // A double click switches between the fit and actual size; the percentage is a button for actual size.
    await act(async () => { stage.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })) })
    expect(zoom()).toBe(1)
    await act(async () => { stage.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })) })
    expect(zoom()).toBe(0.5)
    await act(async () => { container.querySelector<HTMLButtonElement>('.image-bar-zoom')!.click() })
    expect(zoom()).toBe(1)
    // Far in, single pixels are drawn as squares.
    await act(async () => { for (let step = 0; step < 7; step++) handle().zoom('zoom-in') })
    expect(stage.dataset.pixels).toBe('true')
  })

  it('cannot be dragged out of sight', async () => {
    const { content, stage } = await open({ width: 400, height: 300 })
    const press = (type: string, x: number, y: number) => stage.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: x, clientY: y, button: 0 }))
    stage.setPointerCapture = () => undefined
    await act(async () => { press('pointerdown', 100, 100); press('pointermove', 900, 700); press('pointerup', 900, 700) })
    // The whole picture is in view, so there is nowhere to move it.
    expect(content.style.transform).toBe('translate(0px, 0px) scale(1)')
  })

  it('says so when the picture cannot be shown, in the language of the app', async () => {
    const { container, image } = await open(null, true)
    expect(container.querySelector('[role="status"]')?.textContent).toBe('Opening image…')
    await act(async () => { image.dispatchEvent(new Event('error')) })
    expect(container.querySelector('[role="alert"]')?.textContent).toContain('cannot be shown')
    expect(container.querySelector('img')).toBeNull()
    expect(container.querySelector('.image-bar')).toBeNull()
  })

  it('draws an SVG that states no size at a width of its own', async () => {
    const { image, container } = await open({ width: 0, height: 0 })
    expect(image.style.width).toBe('640px')
    expect(container.querySelector('.image-bar-size')).toBeNull()
  })
})
