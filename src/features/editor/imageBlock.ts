import type { Ctx } from '@milkdown/kit/ctx'
import type { NodeSchema } from '@milkdown/kit/transformer'
import { splitImageScale, withImageScale } from '../../core/markdown/imageScale'

/**
 * Milkdown's image block keeps its scale in the image's description and drops what was there: `![Chart](a.png)` was
 * saved as `![1.00](a.png)`, and `![2024](a.png)` shown 2024 times as high. The block therefore remembers the
 * description (`alt`). Use with `ctx.update(imageBlockSchema.key, …)`.
 */
export function withImageAlt(base: (ctx: Ctx) => NodeSchema): (ctx: Ctx) => NodeSchema {
  return (ctx) => {
    const schema = base(ctx)
    return {
      ...schema,
      attrs: { ...schema.attrs, alt: { default: '', validate: 'string' } },
      parseDOM: schema.parseDOM?.map((rule) => ({
        ...rule,
        getAttrs: (dom: HTMLElement) => {
          const attrs = rule.getAttrs?.(dom)
          return attrs ? { ...attrs, alt: dom.getAttribute('alt') ?? '' } : attrs ?? null
        },
      })),
      parseMarkdown: {
        match: schema.parseMarkdown.match,
        runner: (state, node, type) => {
          const alt = (node.alt as string | null | undefined) ?? ''
          state.addNode(type, { src: node.url as string, caption: (node.title as string | null | undefined) ?? '', alt, ratio: splitImageScale(alt).scale })
        },
      },
      toMarkdown: {
        match: schema.toMarkdown.match,
        runner: (state, node) => {
          state.openNode('paragraph')
          state.addNode('image', undefined, undefined, { title: node.attrs.caption as string, url: node.attrs.src as string, alt: withImageScale(node.attrs.alt as string, node.attrs.ratio as number) })
          state.closeNode()
        },
      },
    }
  }
}
