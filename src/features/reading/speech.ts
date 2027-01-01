import { PAUSES, spokenText, splitSentences } from '../../core/speech'
import type { Match, Passage } from './anchors'

export type Line = Match & { text: string; pause: number }
export type SpeechEvent = { session: string; status: 'done' | 'error' | 'stopped' }

function prose(block: Passage) {
  if (!block.node.querySelector('code,.katex,sup,svg,button,math,[aria-hidden=true]')) return block.text
  const walker = block.node.ownerDocument.createTreeWalker(block.node, 4)
  let text = ''
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const value = node.nodeValue ?? ''
    text += node.parentElement?.closest('code,.katex,sup,svg,button,math,[aria-hidden=true]') ? ' '.repeat(value.length) : value
  }
  return text
}

export function queueFor(page: Passage[]) {
  const queue: Line[] = []
  for (const block of page) {
    if (block.node.closest('pre,table,figure,.mermaid-preview,.mermaid-diagram,.cm-editor,.mino-toc,.katex-display')) continue
    const text = prose(block)
    const before = queue.length
    for (const [from, end] of splitSentences(text)) {
      // Even uninterrupted prose must fit a single native call. Avoid splitting a surrogate pair.
      for (let start = from; start < end;) {
        let stop = Math.min(start + 1500, end)
        if (stop < end && /[\uD800-\uDBFF]/.test(text[stop - 1])) stop--
        const part = text.slice(start, stop)
        const said = spokenText(part, /\p{Script=Han}/u.test(part) ? 'zh' : 'en')
        if (said) queue.push({ block, start, end: stop, text: said, pause: PAUSES.sentence })
        start = stop
      }
    }
    if (before < queue.length) {
      const heading = /^H[1-6]$/.test(block.node.tagName)
      if (heading && before) queue[before - 1].pause = Math.max(queue[before - 1].pause, PAUSES.beforeHeading)
      queue[queue.length - 1].pause = heading ? PAUSES.heading : block.node.closest('li') ? PAUSES.item : PAUSES.paragraph
    }
  }
  return queue
}

export function firstLine(queue: Line[], block: Passage | undefined, offset = 0) {
  if (!block) return 0
  const i = queue.findIndex(line => line.block.index > block.index || (line.block.index === block.index && line.end > offset))
  return i < 0 ? Math.max(queue.length - 1, 0) : i
}

export function sleepTimer(stop: () => void) {
  let timer: ReturnType<typeof setTimeout> | undefined
  return (minutes: number) => {
    clearTimeout(timer)
    if (minutes > 0) timer = setTimeout(stop, minutes * 60000)
  }
}
