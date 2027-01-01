import { readerText } from '../readerWords'
import { useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { DocumentWorkspace } from '../useDocumentWorkspace'
import { selectionMatch, visibleBlock, toRange, type Passage } from '../../features/reading/anchors'
import { paint } from '../../features/reading/annotations'
import { firstLine, queueFor, sleepTimer, type SpeechEvent } from '../../features/reading/speech'
import { player, type Playback } from '../../features/reading/player'

export function ListenBar({ w, page }: { w: DocumentWorkspace; page: Passage[] }) {
  const t = readerText(w.settings.language)
  const [open, setOpen] = useState(false)
  return <>
    <button aria-pressed={open} onMouseDown={e => e.preventDefault()} onClick={() => setOpen(!open)}>{t('朗读')}</button>
    {open && <Controls w={w} page={page} close={() => setOpen(false)} />}
  </>
}

function Controls({ w, page, close }: { w: DocumentWorkspace; page: Passage[]; close: () => void }) {
  const t = readerText(w.settings.language)
  const { reader, documentScroller, document: { token } } = w
  const queue = useMemo(() => queueFor(page), [page])
  const [state, setState] = useState<Playback>({ index: 0, mode: 'idle' })
  const [voices, setVoices] = useState<string[] | null>(null)
  const [ready, setReady] = useState(false)
  const [follow, setFollow] = useState(true)
  const [minutes, setMinutes] = useState(0)
  const options = useRef({ voice: 0, rate: 0 })
  // Preserve click order even when Tauri dispatches two commands on different workers.
  const commands = useRef(Promise.resolve<unknown>(undefined))
  const current = useMemo(() => player(queue, (session, kind, line) => {
    const action = kind === 'speak' ? { kind, token, text: line?.text, ...options.current } : { kind }
    const result = commands.current.then(() => invoke('local_speech', { session, action }))
    commands.current = result.catch(() => undefined)
    return result
  }, setState), [token, queue])
  const timer = useMemo(() => sleepTimer(() => { current.stop(); setMinutes(0) }), [current])
  const active = state.mode !== 'idle'
  useEffect(() => {
    let alive = true
    const off = getCurrentWindow().listen<SpeechEvent>('reading-speech', event => current.event(event.payload))
    void off.then(() => { if (alive) setReady(true) }, () => { if (alive) setVoices([]) })
    void invoke<string[]>('local_speech', { session: 'list', action: { kind: 'voices' } })
      .then(names => { if (alive) setVoices(names) }, () => { if (alive) setVoices([]) })
    return () => {
      alive = false
      timer(0)
      current.stop()
      void off.then(remove => remove(), () => {})
    }
  }, [current, timer])
  useEffect(() => {
    reader.current.speaking = state.mode === 'playing'
    return () => { reader.current.speaking = false }
  }, [state.mode, reader])
  useEffect(() => {
    const root = documentScroller()
    if (!active || !root) return
    function manual() { setFollow(false) }
    function key(e: KeyboardEvent) {
      if (['ArrowUp', 'ArrowDown', 'PageDown', 'PageUp', 'Home', 'End', ' '].includes(e.key)) manual()
    }
    const events = ['wheel', 'touchstart', 'pointerdown']
    events.forEach(type => root.addEventListener(type, manual, { passive: true }))
    window.addEventListener('keydown', key)
    return () => {
      events.forEach(type => root.removeEventListener(type, manual))
      window.removeEventListener('keydown', key)
    }
  }, [documentScroller, active])
  useEffect(() => {
    const root = documentScroller()
    if (!active || !root) return
    const range = toRange(queue[state.index])
    if (!range) return
    if (follow && !reader.current.paused) {
      const rect = range.getBoundingClientRect()
      const area = root.getBoundingClientRect()
      if (rect.top < area.top + 24 || rect.bottom > area.bottom - 140) root.scrollTop += rect.top - area.top - area.height / 3
    }
    return paint('mino-speech', [range])
  }, [queue, active, state.index, follow, reader, documentScroller])
  function start() {
    const root = documentScroller()
    if (!root) return
    const selection = window.getSelection()
    const picked = selection?.rangeCount ? selectionMatch(page, selection.getRangeAt(0)) : null
    let i = firstLine(queue, picked?.block ?? visibleBlock(root, page), picked?.start)
    if (!picked) {
      const top = root.getBoundingClientRect().top
      while (i + 1 < queue.length && (toRange(queue[i])?.getBoundingClientRect().bottom ?? top) < top) i++
    }
    setFollow(true)
    current.play(i)
  }
  return <div className="reading-selection speech-controls" role="group" aria-label={t('离线朗读')} onMouseDown={e => {
    if ((e.target as HTMLElement).tagName === 'BUTTON') e.preventDefault()
  }}>
    {voices === null ? t('正在读取本机语音…') : !voices.length ? t('未找到可用的 Windows 本机桌面语音') : !queue.length ? t('没有可朗读的正文') : <>
      <select aria-label={t('本机语音')} onChange={e => { options.current.voice = e.target.selectedIndex }}>
        {voices.map((name, i) => <option key={i}>{name}</option>)}
      </select>
      <select aria-label={t('语速')} defaultValue="0" onChange={e => { options.current.rate = Number(e.target.value) }}>
        {[-4, -2, 0, 2, 4, 6].map(rate => <option value={rate} key={rate}>{rate ? t('语速') + ' ' + (rate > 0 ? '+' : '') + rate : t('正常语速')}</option>)}
      </select>
      <select aria-label={t('睡眠定时')} value={minutes} onChange={e => { const n = Number(e.target.value); timer(n); setMinutes(n) }}>
        {[0, 5, 15, 30, 60].map(n => <option value={n} key={n}>{n ? t('{n} 分钟', { n }) : t('不定时')}</option>)}
      </select>
      {!active ? <button disabled={!ready} onClick={start}>{t('从这里开始')}</button> : <>
        <button disabled={state.index === 0} onClick={() => current.play(state.index - 1)}>{t('上句')}</button>
        <button onClick={current.toggle}>{t(state.mode === 'playing' ? '暂停' : '继续')}</button>
        <button disabled={state.index + 1 >= queue.length} onClick={() => current.play(state.index + 1)}>{t('下句')}</button>
        <button onClick={() => { current.stop(); timer(0); setMinutes(0) }}>{t('停止')}</button>
        {!follow && <button onClick={() => setFollow(true)}>{t('回到朗读处')}</button>}
      </>}
      {state.error && <span role="alert">{t(state.error)}</span>}
    </>}
    <button onClick={close} aria-label={t('关闭朗读')}>×</button>
  </div>
}
