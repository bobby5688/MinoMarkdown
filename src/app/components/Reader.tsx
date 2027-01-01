import { readerText } from '../readerWords'
import { useEffect, useState } from 'react'
import { ListenBar } from './ListenBar'
import { isWindows } from '../../core/platform'
import { invoke } from '@tauri-apps/api/core'
import { useVolume } from './Shelf'
import { paint } from '../../features/reading/annotations'
import { Bilingual } from './Bilingual'
import { Notebook } from './Notebook'
import './reader.css'
import { indexPage, type Passage, type Place } from '../../features/reading/anchors'
import { trackPosition } from '../../features/reading/progress'
import type { DocumentWorkspace } from '../useDocumentWorkspace'

export default function Reader({ workspace: w }: { workspace: DocumentWorkspace }) {
  const t = readerText(w.settings.language)
  const { documentScroller, hasSessionScroll, reader, readingPlaces, desktop, document: doc } = w
  const appearanceReady = useVolume(w)
  const token = doc.token
  const [page, setPage] = useState<Passage[]>([])
  const [error, setError] = useState('')
  useEffect(() => {
    if (!appearanceReady) return
    const root = documentScroller()
    if (!root) return
    const blocks = indexPage(root)
    setPage(blocks)
    const session = readingPlaces.current.get(doc.id)
    return trackPosition(root, blocks, reader.current, !session && hasSessionScroll(),
      async () => {
        const place = session ?? (desktop ? await invoke<Place | null>('reading_position', { token }) : null)
        if (place) {
          // The workspace writes the book's font settings in a parent effect. Measure after layout.
          await new Promise(requestAnimationFrame)
          await root.ownerDocument.fonts.ready
        }
        return place
      },
      place => desktop ? invoke('save_position', { token, place }) : Promise.resolve(),
      () => setError('无法保存或恢复阅读位置'), place => readingPlaces.current.set(doc.id, place))
  }, [appearanceReady, token, doc.id, documentScroller, hasSessionScroll, reader, readingPlaces, desktop, w.previewHtml])
  const [back, setBack] = useState<(() => void) | null>(null)
  useEffect(() => {
    const bridge = reader.current
    const root = documentScroller()
    if (!root || !page.length) return
    let origin: { top: number; focus: HTMLElement | null } | undefined
    let timer: number | undefined
    let clear = () => {}
    bridge.jump = index => {
      const block = page[index]
      if (!block) return
      origin ??= { top: root.scrollTop, focus: document.activeElement as HTMLElement | null }
      bridge.paused = true
      window.clearTimeout(timer)
      clear()
      const range = document.createRange()
      range.selectNodeContents(block.node)
      clear = paint('mino-source', [range])
      timer = window.setTimeout(clear, 3500)
      block.node.scrollIntoView({ block: 'center' })
      setBack(() => () => {
        if (origin) {
          root.scrollTop = origin.top
          origin.focus?.focus({ preventScroll: true })
        }
        origin = undefined
        bridge.paused = false
        clear()
        setBack(null)
      })
    }
    return () => { clear(); window.clearTimeout(timer); delete bridge.jump; bridge.paused = false }
  }, [reader, page, documentScroller])
  if (!page.length) return null
  return <div className="reading-tools">
    {desktop && isWindows && <ListenBar w={w} page={page} />}
    <Notebook w={w} page={page} report={setError} />
    {w.ai.available && w.ai.config.enabled && <Bilingual w={w} page={page} />}
    {desktop && <button onClick={() => w.setShelfOpen(!w.shelfOpen)}>{t('书架')}</button>}
    {back ? <button onClick={back}>{t('返回提问处')}</button> : <button onClick={() => reader.current.reset?.()}>{t('从头阅读')}</button>}
    {error && <button role="alert" onClick={() => setError('')}>{t(error)} ×</button>}
  </div>
}
