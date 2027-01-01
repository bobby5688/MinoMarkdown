import { readerText } from '../readerWords'
import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { DocumentWorkspace } from '../useDocumentWorkspace'
import { readingStyles } from '../../features/reading/styles'
import { activityClock, type Appearance, type Volume } from '../../features/reading/shelf'
import './reader.css'

export function useVolume(w: DocumentWorkspace) {
  const { desktop, setVolume, reader, document: { id, token, name, revision } } = w
  const [loaded, setLoaded] = useState(false)
  useEffect(() => {
    if (!desktop || !token) return
    let active = true
    void invoke<Volume>('visit_book', { token }).then(book => {
      if (active) setVolume({ doc: id, book })
    }).catch(() => { if (active) setVolume(null) })
      .finally(() => { if (active) setLoaded(true) })
    return () => { active = false }
  }, [id, token, desktop, name, revision, setVolume])
  const bookId = w.volume?.doc === id ? w.volume.book.id : null
  useEffect(() => {
    if (!bookId) return
    const clock = activityClock(Date.now())
    const touch = () => clock.touch(Date.now())
    const tick = () => clock.tick(Date.now(), !document.hidden && document.hasFocus(), !!reader.current.speaking)
    async function flush() {
      tick()
      const seconds = clock.drain()
      if (seconds) await invoke('update_book', { id: bookId, action: { kind: 'time', seconds } }).catch(() => undefined)
    }
    const events = ['pointerdown', 'keydown', 'wheel', 'touchstart', 'focus']
    events.forEach(e => window.addEventListener(e, touch, { passive: true }))
    const timer = window.setInterval(tick, 2000)
    const persist = window.setInterval(flush, 30000)
    window.addEventListener('blur', flush)
    reader.current.saveTime = flush
    return () => {
      events.forEach(e => window.removeEventListener(e, touch))
      window.removeEventListener('blur', flush)
      window.clearInterval(timer)
      window.clearInterval(persist)
      delete reader.current.saveTime
      flush()
    }
  }, [bookId, reader])
  return loaded || !desktop || !token
}

export default function Shelf({ w }: { w: DocumentWorkspace }) {
  const t = readerText(w.settings.language)
  const [items, setItems] = useState<Volume[]>([])
  const [tab, setTab] = useState(0)
  const [error, setError] = useState('')
  const book = w.volume?.doc === w.document.id ? w.volume.book : null
  async function refresh() {
    try { setItems(await invoke('reading_shelf')) }
    catch { setError(t('读取书架失败，原记录已保留')) }
  }
  useEffect(() => { void refresh() }, [book?.id])
  async function update(id: string, kind: string, value?: boolean | Appearance | null) {
    try {
      await invoke('update_book', { id, action: { kind, value } })
      if (book?.id === id) {
        if (kind === 'reset') w.reader.current.reset?.()
        if (kind === 'remove') w.setVolume(null)
        if (kind === 'style') w.setVolume({ doc: w.document.id, book: { ...book, appearance: value as Appearance | null } })
      }
      await refresh()
    } catch { setError(t('书架未更新，请刷新后重试')) }
  }
  const current: Appearance = book?.appearance ?? { size: w.settings.editorFontSize, line: w.settings.editorLineHeight, theme: w.style.id }
  const style = (patch: Partial<Appearance>) => { if (book) void update(book.id, 'style', { ...current, ...patch }) }
  const filtered = items.filter(item => [true, item.favorite, !item.finished, item.finished][tab])
  return <aside className="outline-panel reading-side shelf-panel" aria-label={t('我的书架')}>
    <div className="sidebar-heading" data-tauri-drag-region><strong data-tauri-drag-region>{t('我的书架')}</strong><button onClick={() => w.setShelfOpen(false)}>{t('关闭')}</button></div>
    <nav className="note-filters">{['最近阅读', '收藏', '待读', '已读'].map((name, i) =>
      <button key={name} aria-pressed={tab === i} onClick={() => setTab(i)}>{t(name)}</button>)}</nav>
    {book && w.reading && <details className="book-appearance">
      <summary>{t('仅此文档')} · {t(book.appearance ? '独立外观' : '跟随全局')}</summary>
      <label>{t('字号')} <select value={current.size} onChange={e => style({ size: Number(e.target.value) })}>
        {Array.from({ length: 29 }, (_, i) => <option key={i}>{12 + i}</option>)}</select></label>
      <label>{t('行距')} <select value={current.line} onChange={e => style({ line: e.target.value as Appearance['line'] })}>
        <option value="compact">{t('紧凑')}</option><option value="comfortable">{t('舒适')}</option><option value="relaxed">{t('宽松')}</option></select></label>
      <label>{t('风格')} <select value={current.theme} onChange={e => style({ theme: e.target.value as Appearance['theme'] })}>
        {readingStyles.map(s => <option key={s.id} value={s.id}>{w.t(s.name)}</option>)}</select></label>
      <button onClick={() => void update(book.id, 'style', null)}>{t('恢复跟随全局')}</button>
    </details>}
    {error && <p role="alert">{error} <button onClick={() => void w.openDocument()}>{t('重新选择')}</button></p>}
    <div className="note-rows">
      {!filtered.length && <p>{t('这里还没有文档。打开 Markdown 开始阅读。')}</p>}
      {filtered.map(item => <section key={item.id}>
        <button className="book-title" onClick={async () => {
          if (!item.available) { void w.openDocument(); return }
          if (!await w.openRecent('recent:book:' + item.id)) setError(t('文件已变化或无法打开，请重新选择'))
        }}>{item.name}{!item.available && ' · ' + t('重新选择')}</button>
        <p>{Math.round(item.progress * 100)}% · {t('{n} 分钟', { n: Math.floor(item.seconds / 60) })} · {new Date(item.opened * 1000).toLocaleDateString()}</p>
        <button aria-pressed={item.favorite} onClick={() => void update(item.id, 'favorite', !item.favorite)}>{t(item.favorite ? '取消收藏' : '收藏')}</button>
        <button onClick={() => void update(item.id, 'finish', !item.finished)}>{t(item.finished ? '标为待读' : '标为已读')}</button>
        <button onClick={() => void update(item.id, 'reset')}>{t('清进度')}</button>
        <button onClick={async () => { if (await w.askFirst(t('移出书架并清除单篇外观和计时？保留文件、进度与批注。'))) void update(item.id, 'remove') }}>{t('移出')}</button>
      </section>)}
    </div>
  </aside>
}
