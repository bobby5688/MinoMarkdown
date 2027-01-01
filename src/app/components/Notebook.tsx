import { readerText } from '../readerWords'
import { isImeKey } from '../ime'
import { useEffect, useMemo, useRef, useState } from 'react'
import { NoteExport } from './NoteExport'
import { createPortal } from 'react-dom'
import { invoke } from '@tauri-apps/api/core'
import type { DocumentWorkspace } from '../useDocumentWorkspace'
import { selectionMatch, type Match, type Passage } from '../../features/reading/anchors'
import { filterRows, rebind, colors, newMark, paintNotes, resolveNotes, type Book, type Color, type Note } from '../../features/reading/annotations'

export function Notebook({ w, page, report }: { w: DocumentWorkspace; page: Passage[]; report: (message: string) => void }) {
  const t = readerText(w.settings.language)
  const { reader, document: { token, revision }, desktop } = w
  const [book, setBook] = useState<Book | null>(null)
  const [blocked, setBlocked] = useState(false)
  const [draft, setDraft] = useState<Note | null>(null)
  const [selection, setSelection] = useState<Match | null>(null)
  const [filter, setFilter] = useState('')
  const [query, setQuery] = useState('')
  const toggle = useRef<HTMLButtonElement>(null)
  useEffect(() => () => w.setNotesOpen(false), [w.setNotesOpen])
  const saving = useRef(false)
  const rows = useMemo(() => resolveNotes(page, book?.items ?? [], revision), [page, book, revision])
  useEffect(() => paintNotes(rows), [rows])

  async function reload(confirm = false) {
    try {
      const data = desktop ? await invoke<Book>('reading_notes', { token, confirm }) : { generation: 0, items: [], changed: false }
      setBook(data)
      setBlocked(false)
    } catch (e) {
      if (String(e).includes('CONFIRM_DOCUMENT')) setBlocked(true)
      else report(t('批注读取失败，原记录已保留'))
    }
  }
  useEffect(() => { void reload() }, [token])
  async function save(items: Note[]) {
    if (!book || saving.current) return
    saving.current = true
    try {
      const updated = desktop ? await invoke<Book>('reading_notes', { token, confirm: book.changed, generation: book.generation, items })
        : { generation: book.generation + 1, items, changed: false }
      setBook(updated)
      setDraft(null)
      setSelection(null)
      window.getSelection()?.removeAllRanges()
    } catch (e) {
      if (String(e).includes('CONFLICT')) {
        report(t('批注已变更，已重新读取。请核对后再保存'))
        await reload(book.changed)
      } else report(t('批注未保存，请检查存储空间或缩短内容'))
    } finally { saving.current = false }
  }
  function put(note: Note) {
    if (book) void save([...book.items.filter(item => item.id !== note.id), note])
  }
  function mark(id: string) {
    if (!book || !selection || !selection.block.node.isConnected || selection.block.node.textContent !== selection.block.text) return
    if (id === 'note') setDraft(newMark(selection, 'yellow', revision))
    else if (Object.hasOwn(colors, id)) put(newMark(selection, id as Color, revision))
  }
  useEffect(() => {
    const bridge = reader.current
    bridge.mark = mark
    bridge.selected = () => selection?.block.text.slice(selection.start, selection.end) ?? ''
    return () => { delete bridge.mark; delete bridge.selected }
  })
  useEffect(() => {
    function update() {
      const sel = window.getSelection()
      if (!sel?.rangeCount || sel.isCollapsed) { setSelection(null); return }
      const range = sel.getRangeAt(0)
      const match = selectionMatch(page, range)
      setSelection(match)
      if (!match && w.documentScroller()?.contains(range.startContainer)) report('请选择同一正文段落内的文字，最多 4096 字符')
      else if (match) report('')
    }
    document.addEventListener('selectionchange', update)
    return () => document.removeEventListener('selectionchange', update)
  }, [page, w.documentScroller, report])
  if (blocked) return <button onClick={() => void reload(true)}>{t('原文有变化，确认是同一文档并查看旧批注')}</button>
  if (!book) return null
  const visible = filterRows(rows, filter, query)
  const close = () => { w.setNotesOpen(false); toggle.current?.focus() }
  return <>
    <button ref={toggle} aria-pressed={w.notesOpen} onClick={() => w.setNotesOpen(!w.notesOpen)}>{t('批注')} {rows.length}</button>
    {w.notesOpen && w.notesHost.current && createPortal(
      <aside className="outline-panel reading-side" aria-label={t('阅读批注')} onKeyDown={e => { if (e.key === 'Escape' && !isImeKey(e)) close() }}>
        <div className="sidebar-heading">
          <button onClick={() => { close(); w.updateSettings({ showOutline: true }) }}>{t('大纲')}</button>
          <strong>{t('批注')} {visible.length}</strong>
          <button aria-label={t('关闭批注')} onClick={close}>×</button>
        </div>
        <div className="note-filters">
          <input type="search" aria-label={t('搜索摘录或批注')} placeholder={t('搜索摘录或批注')} value={query} onChange={e => setQuery(e.target.value)} />
          <select value={filter} aria-label={t('颜色筛选')} onChange={e => setFilter(e.target.value)}>
            <option value="">{t('全部')}</option>
            {Object.entries(colors).map(([color, name]) => <option key={color} value={color}>{t(name)}</option>)}
          </select>
        </div>
        <div className="note-rows">
          {!visible.length && <p>{t(rows.length ? '没有匹配的批注' : '选中正文，添加划线或批注。')}</p>}
          {visible.map(({ item, match }) => <section key={item.id}>
            <strong>{match ? match.block.title || t('正文') : t('待重新定位')}</strong>
            <button className="note-quote" disabled={!match} data-mark={item.color} title={t(colors[item.color])}
              onClick={() => match?.block.node.scrollIntoView({ block: 'center' })}>{item.quote}</button>
            {item.note && <p>{item.note}</p>}
            <button onClick={() => setDraft(item)}>{t('编辑')}</button>
            <button onMouseDown={e => e.preventDefault()} onClick={() => {
              if (!selection) return report(t('请先在正文中选中新的范围'))
              setDraft(rebind(item, selection, revision))
            }}>{t('重新定位')}</button>
            <button onClick={async () => { if (await w.askFirst(t('删除这条划线和批注？'))) void save(book.items.filter(n => n.id !== item.id)) }}>{t('删除')}</button>
          </section>)}
        </div>
        <div className="note-actions">
          <NoteExport w={w} rows={rows} visible={visible} report={report} />
          <button onClick={() => { setDraft(null); void reload(book.changed) }}>{t('刷新')}</button>
          <button disabled={!rows.length} onClick={async () => { if (await w.askFirst(t('删除这篇文档的所有批注和摘录？此操作无法撤销。'))) void save([]) }}>{t('清空批注')}</button>
        </div>
      </aside>, w.notesHost.current)}
    {selection && !draft && <div role="toolbar" className="reading-selection" aria-label={t('选区操作')} onMouseDown={e => e.preventDefault()}>
      {Object.entries(colors).map(([color, label]) => <button key={color} data-mark={color} aria-label={t(label + '划线')} title={t(label + '划线')} onClick={() => mark(color)}>{t(label)[0]}</button>)}
      <button onClick={() => mark('note')}>{t('批注')}</button>
      <button onClick={() => void w.writeClipboard(reader.current.selected?.() ?? '').catch(() => report(t('复制失败')))}>{t('复制')}</button>
      {w.ai.available && w.ai.config.enabled && <button onClick={() => {
        if (!w.ai.config.consented) w.ai.toggleOpen()
        else { w.ai.setOpen(true); void w.ai.runSelection('explain') }
      }}>{t('解释')}</button>}
    </div>}
    {draft && <div role="dialog" className="reading-draft" aria-label={t('编辑批注')} onKeyDown={e => { if (e.key === 'Escape' && !isImeKey(e)) setDraft(null) }}>
      <q>{draft.quote}</q>
      <textarea autoFocus aria-label={t('我的批注')} maxLength={16000} value={draft.note} onChange={e => setDraft({ ...draft, note: e.target.value })} />
      <select aria-label={t('划线颜色')} value={draft.color} onChange={e => setDraft({ ...draft, color: e.target.value as Color })}>
        {Object.entries(colors).map(([color, name]) => <option key={color} value={color}>{t(name)}</option>)}
      </select>
      <button onClick={() => setDraft(null)}>{t('取消')}</button>
      <button onClick={() => put(draft)}>{t('保存批注')}</button>
    </div>}
  </>
}
