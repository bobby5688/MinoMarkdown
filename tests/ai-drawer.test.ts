// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { AiDrawer } from '../src/app/components/AiDrawer'
import type { DocumentWorkspace } from '../src/app/useDocumentWorkspace'
import { disabledConfig } from '../src/features/ai/client'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let container: HTMLDivElement
let root: Root
const ask = vi.fn(async () => undefined)
const setEffort = vi.fn()
const pickModel = vi.fn(async () => true)

function show(effort = '') {
  const ai = { ask, setEffort, pickModel, open: true, config: { ...disabledConfig, enabled: true, consented: true, hasKey: true, provider: 'openai', model: 'gpt-7' }, turns: [], suggestions: [], fetchedModels: ['gpt-7', 'gpt-6'], modelsError: null, effort }
  const workspace = { ai, document: { name: 'a.md' }, settings: { aiWidth: 400, language: 'zh-CN' }, t: (text: string) => text } as unknown as DocumentWorkspace
  act(() => root.render(createElement(AiDrawer, { workspace })))
}
const find = <T extends HTMLElement>(selector: string) => container.querySelector<T>(selector)!
const press = (target: HTMLElement, init: KeyboardEventInit) => act(() => { target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init })) })

beforeEach(() => {
  vi.clearAllMocks()
  Element.prototype.scrollTo = () => undefined
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})
afterEach(() => { act(() => root.unmount()); container.remove() })

it('does not send a question with the Enter that takes an input method’s candidate', () => {
  show()
  const input = find<HTMLTextAreaElement>('textarea')
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, '那 pi')
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
  // WebKit sends this Enter after the composition has ended: only its key code tells it apart.
  press(input, { key: 'Enter', keyCode: 229 } as KeyboardEventInit)
  press(input, { key: 'Enter', isComposing: true })
  press(input, { key: 'Enter', shiftKey: true })
  expect(ask).not.toHaveBeenCalled()
  press(input, { key: 'Enter', keyCode: 13 } as KeyboardEventInit)
  expect(ask).toHaveBeenCalledWith('那 pi')
})

it('chooses the thinking effort on a slider that shows no value until one is chosen', () => {
  show()
  expect(find('.model-button').textContent).toBe('gpt-7默认')
  act(() => find('.model-button').click())
  const slider = find('[role="slider"]')
  expect(slider.getAttribute('aria-valuetext')).toBe('默认')
  expect(slider.dataset.level).toBeUndefined()
  press(slider, { key: 'ArrowRight' })
  expect(setEffort).toHaveBeenLastCalledWith('low')
  slider.setPointerCapture = () => undefined
  slider.getBoundingClientRect = () => ({ left: 100, width: 266 }) as DOMRect
  for (const [clientX, level] of [[104, 'low'], [230, 'medium'], [360, 'high']] as const) {
    act(() => { slider.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0, clientX })) })
    expect(setEffort).toHaveBeenLastCalledWith(level)
  }
  show('high')
  expect(slider.dataset.level).toBe('high')
  act(() => find('[aria-label="改回默认强度"]').click())
  expect(setEffort).toHaveBeenLastCalledWith('')
})

it('changes the model behind its name, and closes on Escape and on a press elsewhere', () => {
  show()
  act(() => find('.model-button').click())
  act(() => find('.model-panel-name').click())
  act(() => find('[data-model="gpt-6"]').click())
  expect(pickModel).toHaveBeenCalledWith('gpt-6')
  // Back at the slider, for the effort of the new model.
  press(find('[role="slider"]'), { key: 'Escape' })
  expect(find('.model-panel')).toBeNull()
  expect(document.activeElement).toBe(find('.model-button'))
  act(() => find('.model-button').click())
  act(() => { find('.ai-header').dispatchEvent(new MouseEvent('pointerdown', { bubbles: true })) })
  expect(find('.model-panel')).toBeNull()
})
