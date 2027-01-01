import { summaryInput } from '../../features/ai/noteSummary'
import { CONTEXT_BUDGET } from '../../features/ai/prompts'
import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Located } from '../../features/reading/annotations'
import { readingNotes } from '../../features/reading/notes'
import type { DocumentWorkspace } from '../useDocumentWorkspace'

export function NoteExport({ w, rows, visible, report }: { w: DocumentWorkspace; rows: Located[]; visible: Located[]; report: (text: string) => void }) {
  const [open, setOpen] = useState(false)
  const [all, setAll] = useState(false)
  const [busy, setBusy] = useState(false)
  const selected = all ? rows : visible
  const { token, name } = w.document
  const [summary, setSummary] = useState('')
  const [include, setInclude] = useState(false)
  const [message, setMessage] = useState('')
  const [generating, setGenerating] = useState(false)
  const controller = useRef<AbortController | null>(null)
  const canSend = open && w.ai.config.enabled && w.ai.config.consented
  const text = canSend ? summaryInput(selected) : ''
  useEffect(() => {
    setSummary('')
    setInclude(false)
    setGenerating(false)
    setMessage('')
    return () => controller.current?.abort()
  }, [text, canSend, token, all])
  const markdown = open ? readingNotes(name, selected, canSend && include ? summary : '') : ''
  async function generate() {
    const request = new AbortController()
    controller.current = request
    setGenerating(true)
    setMessage('')
    setSummary('')
    setInclude(false)
    try {
      const answer = await w.ai.summarizeNotes(text, request.signal)
      if (!request.signal.aborted) setSummary(answer)
    } catch {
      if (!request.signal.aborted) setMessage('摘要生成失败，可重试或直接导出')
    } finally { if (controller.current === request) setGenerating(false) }
  }
  async function save() {
    setBusy(true)
    try {
      const file = await invoke<string | null>('save_note_beside', { token, markdown, name: name.replace(/\.(md|markdown)$/i, '') + '-阅读笔记.md' })
      if (file) { setOpen(false); report('已导出 ' + file) }
    } catch { report('无法导出，请选择未打开的其他 Markdown 文件') }
    finally { setBusy(false) }
  }
  return <>
    <button disabled={!rows.length} onClick={() => setOpen(true)}>导出笔记</button>
    {open && <div role="dialog" className="notes-export" aria-label="导出阅读笔记">
      <label><input type="checkbox" checked={all} onChange={e => setAll(e.target.checked)} />导出全部，忽略筛选</label>
      {canSend && text && <details>
        <summary>可选 · 生成 AI 摘要</summary>
        <p>仅发送下列摘录给 {w.ai.config.provider}，不含批注及对话记录。</p>
        <pre>{text}</pre>
        {text.length > CONTEXT_BUDGET ? <p>摘录过长，请缩小筛选范围</p>
          : generating ? <button onClick={() => controller.current?.abort()}>取消生成</button>
          : <button onClick={() => void generate()}>确认发送并生成</button>}
        {message && <p role="alert">{message}</p>}
        {summary && <><pre>{summary}</pre><label><input type="checkbox" checked={include} onChange={e => setInclude(e.target.checked)} />将摘要加入笔记</label></>}
      </details>}
      <pre>{markdown || '没有符合筛选条件的批注'}</pre>
      <button disabled={busy} onClick={() => setOpen(false)}>取消</button>
      <button disabled={busy || !markdown} onClick={() => void save()}>另存 Markdown · {selected.length} 条</button>
    </div>}
  </>
}
