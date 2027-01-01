// @vitest-environment jsdom
import { afterEach, describe, expect, it } from 'vitest'
import { editorViewCtx } from '@milkdown/kit/core'
import { DOMParser, DOMSerializer } from '@milkdown/kit/prose/model'
import type { EditorView } from '@milkdown/kit/prose/view'
import { splitImageScale } from '../src/core/markdown/imageScale'
import { EditorAdapter } from '../src/features/editor/EditorAdapter'
import { renderMarkdownPreview } from '../src/features/preview/renderMarkdownPreview'
import './helpers/jsdomLayout'

let editor: EditorAdapter | null = null
afterEach(async () => { await editor?.destroy(); editor = null; document.body.replaceChildren() })

async function open(source: string): Promise<{ save: () => string; view: EditorView }> {
  const root = document.createElement('div')
  document.body.append(root)
  editor = new EditorAdapter(root, source)
  await editor.create()
  const view = (editor as unknown as { crepe: { editor: { action: <T>(run: (ctx: { get: (key: typeof editorViewCtx) => T }) => T) => T } } }).crepe.editor.action<EditorView>((ctx) => ctx.get(editorViewCtx as never))
  return { save: () => editor!.getMarkdown().trim(), view }
}

describe('an image on a line of its own', () => {
  it.each(['![图](a.png)', '![2024](a.png)', '![](a.png)', '![图|0.50](a.png "标题")', '![0.50](a.png)', '![1.00](a.png)', '![a|b](a.png)'])('is saved as it was: %s', async (source) => {
    const { save, view } = await open(source)
    expect(view.state.doc.firstChild!.type.name).toBe('image-block')
    expect(save()).toBe(source)
  })

  it('keeps its description when it is resized, and drops only the scale when it is set back', async () => {
    const { save, view } = await open('![图](a.png)')
    view.dispatch(view.state.tr.setNodeAttribute(0, 'ratio', 0.5))
    expect(save()).toBe('![图|0.50](a.png)')
    view.dispatch(view.state.tr.setNodeAttribute(0, 'ratio', 1))
    expect(save()).toBe('![图](a.png)')
  })

  it('keeps its description when it is copied', async () => {
    const { view } = await open('![图|0.50](a.png)')
    const { doc, schema } = view.state
    const page = document.createElement('div')
    page.append(DOMSerializer.fromSchema(schema).serializeFragment(doc.content))
    expect(DOMParser.fromSchema(schema).parse(page).firstChild!.attrs).toEqual(doc.firstChild!.attrs)
  })

  it('reads only a scale the editor writes as one', () => {
    expect(['2024', '0.5', 'v1.00', '0.00', '图|0.50', '1.25'].map((alt) => splitImageScale(alt).scale)).toEqual([1, 1, 1, 1, 0.5, 1.25])
  })

  it('shows the description without the scale in the preview', () => {
    const html = (source: string) => renderMarkdownPreview(source, '0123456789abcdef0123456789abcdef')
    expect(html('![图|0.50](a.png)')).toContain('alt="图"')
    expect(html('![图|0.50](a.png)')).not.toContain('0.50')
    expect(html('![1.00](a.png)')).not.toContain('1.00')
  })
})
