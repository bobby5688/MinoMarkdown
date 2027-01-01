import { readerText } from '../readerWords'
import { useLayoutEffect, useMemo, useReducer, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { currentPlace, restorePlace, visibleBlock, type Passage } from '../../features/reading/anchors'
import { chapters, translationQueue, type TranslationCache } from '../../features/reading/translation'
import type { DocumentWorkspace } from '../useDocumentWorkspace'

type Props = { w: DocumentWorkspace; page: Passage[] }
const languages = ['简体中文', '繁體中文', 'English', '日本語', '한국어', 'Français', 'Deutsch', 'Español']
const labels = { pending: '待译', done: '完成', expired: '已过期', failed: '失败', oversized: '段落过长，已跳过' }

export function Bilingual({ w, page }: Props) {
  const t = readerText(w.settings.language)
  const { ai, reader, notesHost } = w
  const [start, setStart] = useState<number | null>(null)
  const button = useRef<HTMLButtonElement>(null)
  const origin = useRef<(() => void) | null>(null)
  const opened = start !== null && ai.config.consented
  useLayoutEffect(() => {
    if (opened) return
    origin.current?.()
    origin.current = null
  }, [opened])
  useLayoutEffect(() => () => { origin.current?.() }, [])
  function toggle() {
    if (opened) { setStart(null); return }
    if (!ai.config.consented) { ai.setConsentOpen(true); return }
    const root = w.documentScroller()
    if (!root) return
    const place = currentPlace(root, page)
    const { scrollTop, scrollHeight } = root
    reader.current.interrupt?.()
    reader.current.comparing = true
    origin.current = () => {
      if (root.isConnected) {
        if (place && root.scrollHeight !== scrollHeight) restorePlace(root, page, place)
        else root.scrollTop = scrollTop
        button.current?.focus({ preventScroll: true })
      }
      reader.current.comparing = false
    }
    setStart(visibleBlock(root, page)?.index ?? 0)
  }
  return <>
    <button ref={button} aria-pressed={opened} onClick={toggle}>{t('双语对照')}</button>
    {opened && notesHost.current && createPortal(
      <TranslationPanel w={w} page={page} start={start} close={toggle} />, notesHost.current)}
  </>
}

function TranslationPanel({ w, page, start, close }: Props & { start: number; close: () => void }) {
  const t = readerText(w.settings.language)
  const { ai, document: { draftId, revision } } = w
  const { config, translations } = ai
  const groups = useMemo(() => chapters(page), [page])
  const [chapter, setChapter] = useState(() => Math.max(0, groups.findIndex(g => g.blocks.some(b => b.index === start))))
  const [language, setLanguage] = useState(languages[0])
  const [cache] = useState<TranslationCache>(() => translations.current.get(draftId) ?? new Map())
  useLayoutEffect(() => { translations.current.set(draftId, cache) }, [translations, draftId, cache])
  const group = groups[chapter] ?? groups[0]
  const job = useMemo(() => translationQueue(group, cache, revision, config, language),
    [group, cache, revision, config, language])
  useLayoutEffect(() => job.cancel, [job])
  const [, refresh] = useReducer(n => n + 1, 0)
  function send(retry?: number) {
    void job.run(ai.translatePassage, refresh, retry).finally(refresh)
    refresh()
  }
  const count = job.rows.filter(r => r.state === 'pending' || r.state === 'expired').length
  return <aside className="outline-panel reading-side translation-panel" aria-label={t('章节双语对照')}
    onKeyDown={e => { if (e.key === 'Escape') close() }}>
    <div className="sidebar-heading">
      <strong>{t('双语对照')}</strong>
      <button aria-label={t('关闭双语对照')} onClick={close}>×</button>
    </div>
    <div className="note-filters">
      <select aria-label={t('选择章节')} value={chapter} onChange={e => setChapter(Number(e.target.value))}>
        {groups.map((item, i) => <option key={i} value={i}>{i + 1}. {item.title || t('正文')}</option>)}
      </select>
      <select aria-label={t('目标语言')} value={language} onChange={e => setLanguage(e.target.value)}>
        {languages.map(name => <option key={name}>{name}</option>)}
      </select>
      <span>{t('仅发送下方待译和已过期的原文到 {name}。排除代码、公式、链接地址和私人批注。', { name: `${config.provider} · ${config.model}` })}</span>
      {job.running ? <button onClick={() => { job.cancel(); refresh() }}>{t('取消翻译')}</button>
        : <button disabled={!count} onClick={() => send()}>{t('确认翻译 {n} 段', { n: count })}</button>}
    </div>
    <div className="note-rows" key={chapter}>
      {!job.rows.length && <p>{t('本节没有可翻译的正文。')}</p>}
      {job.rows.map(row => <section key={row.index}>
        <strong>{t('第 {n} 段', { n: row.index + 1 })} · {t(labels[row.state])}</strong>
        {row.state === 'failed' && <button disabled={job.running} onClick={() => send(row.index)}>{t('重试此段')}</button>}
        <button className="note-quote" title={t('定位原文')} onClick={() => page[row.index].node.scrollIntoView({ block: 'center' })}>{row.text}</button>
        {row.result && <p dir="auto">{row.result}</p>}
      </section>)}
    </div>
  </aside>
}
