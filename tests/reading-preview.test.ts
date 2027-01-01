// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, test } from 'vitest'
import { EditorBody } from '../src/app/components/EditorBody'
import type { DocumentWorkspace } from '../src/app/useDocumentWorkspace'
import { indexPage, selectionMatch } from '../src/features/reading/anchors'

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true })

test('updating the shelf keeps preview nodes, reading anchors and active selections until the HTML changes', async () => {
  const container = document.body.appendChild(document.createElement('div'))
  const root = createRoot(container)
  const previewRoot = { current: null as HTMLDivElement | null }
  const render = (previewHtml: string, shelfOpen: boolean) => act(async () => {
    const workspace = { previewRoot, previewHtml, shelfOpen, reading: true, document: { id: 1, kind: 'markdown', mode: 'source-protected' },
      t: (s: string) => s } as unknown as DocumentWorkspace
    root.render(createElement(EditorBody, { workspace }))
  })
  try {
    const html = '<p>这是读者的选区 🌿</p>'
    await render(html, false)
    const page = indexPage(previewRoot.current!)
    const range = document.createRange()
    range.selectNodeContents(page[0].node)
    await render(html, true)
    expect(previewRoot.current!.querySelector('p')).toBe(page[0].node)
    expect(selectionMatch(page, range)?.block).toBe(page[0])
    await render('<p>更新了内容</p>', true)
    expect(page[0].node.isConnected).toBe(false)
    expect(previewRoot.current!.textContent).toBe('更新了内容')
  } finally {
    await act(async () => root.unmount())
    container.remove()
  }
})
