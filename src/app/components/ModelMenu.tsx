import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from 'react'
import { Check, ChevronDown, ChevronLeft, ChevronRight, RefreshCw, RotateCcw } from 'lucide-react'
import './ModelMenu.css'
import { isImeKey } from '../ime'
import type { DocumentWorkspace } from '../useDocumentWorkspace'
import { AUTO_MODEL, isLoopback, modelChoices, providersOf, type AiEffort } from '../../features/ai/client'

/** The menu's own English text: the entry chunk, which holds the shared table, is at its budget. */
const english: Record<string, string> = {
  '默认': 'Default', '低': 'Low', '中': 'Medium', '高': 'High', '自动选择': 'Automatic', '返回': 'Back',
  '模型与思考强度': 'Model and thinking effort',
  '思考强度': 'Thinking effort',
  '改回默认强度': 'Back to the default effort',
  '换模型': 'Change model',
  '低回答快，高想得久；每个模型分别记住': 'Low answers sooner, high thinks longer; remembered for each model',
  '筛选模型': 'Filter models',
  '没有匹配的模型': 'No matching model',
  '服务商': 'Provider',
  '换了服务商，下一个问题前会请你再次确认': 'After changing the provider you confirm again before the next question',
}

/** The stops of the slider, from the quickest answer to the longest thought. */
const levels: readonly (readonly [AiEffort, string])[] = [['low', '低'], ['medium', '中'], ['high', '高']]
/** Half the height of the track: the first and the last stop sit this far from its ends. */
const STOP_INSET = 13
/** A list longer than this gets a filter field. */
const FILTER_FROM = 9

type Translate = (text: string) => string

/** A slider with three stops. Without a choice it has no thumb: the service's own default is not a point on it. */
function EffortSlider({ value, onChange, t }: { value: AiEffort | ''; onChange: (value: AiEffort) => void; t: Translate }) {
  const track = useRef<HTMLDivElement>(null)
  useEffect(() => track.current?.focus({ preventScroll: true }), [])
  const index = levels.findIndex(([id]) => id === value)
  const choose = (next: number) => { const level = levels[Math.max(0, Math.min(levels.length - 1, next))][0]; if (level !== value) onChange(level) }
  const point = (event: ReactPointerEvent<HTMLDivElement>) => {
    const { left, width } = event.currentTarget.getBoundingClientRect()
    choose(Math.round((event.clientX - left - STOP_INSET) / (width - 2 * STOP_INSET) * (levels.length - 1)))
  }
  const onKeyDown = (event: KeyboardEvent) => {
    const next = { ArrowLeft: index - 1, ArrowDown: index - 1, ArrowRight: index + 1, ArrowUp: index + 1, Home: 0, End: levels.length - 1 }[event.key]
    if (next === undefined) return
    event.preventDefault()
    choose(next)
  }
  return <div ref={track} className="effort-slider" role="slider" tabIndex={0} data-level={value || undefined} title={t('低回答快，高想得久；每个模型分别记住')}
    aria-label={t('思考强度')} aria-valuemin={1} aria-valuemax={levels.length} aria-valuenow={index + 1 || undefined} aria-valuetext={t(levels[index]?.[1] ?? '默认')}
    onKeyDown={onKeyDown}
    onPointerDown={(event) => { if (event.button !== 0) return; event.currentTarget.setPointerCapture(event.pointerId); point(event) }}
    onPointerMove={(event) => { if (event.currentTarget.hasPointerCapture(event.pointerId)) point(event) }}>
    <div className="effort-track" aria-hidden="true">{levels.map(([id]) => <i key={id} />)}<b /></div>
    <div className="effort-names" aria-hidden="true">{levels.map(([id, label]) => <span key={id} data-on={id === value || undefined}>{t(label)}</span>)}</div>
  </div>
}

/** The services and the models of the selected one: what it listed, or the built-in suggestions until it has answered. */
export function ModelList({ workspace: w, t, onPicked }: { workspace: DocumentWorkspace; t: Translate; onPicked: () => void }) {
  const { ai } = w
  const [filter, setFilter] = useState('')
  const { config } = ai
  // The old `custom` slot is offered only while it is in use.
  const providers = providersOf(config).filter(({ id }) => id !== 'custom' || config.provider === 'custom')
  const { ids, listed } = modelChoices(config.provider, ai.fetchedModels)
  const all = ids.includes(config.model) ? ids : [config.model, ...ids]
  const words = filter.trim().toLowerCase()
  const shown = words ? all.filter((id) => id.toLowerCase().includes(words)) : all
  const canFetch = config.consented && (config.hasKey || isLoopback(config.baseUrl))
  return <>
    <div className="model-providers" role="group" aria-label={t('服务商')} title={t('换了服务商，下一个问题前会请你再次确认')}>
      {providers.map(({ id, name }) => <button key={id} type="button" data-provider={id} aria-pressed={id === config.provider} onClick={() => { if (id !== config.provider) { setFilter(''); void ai.saveConfig({ provider: id }) } }}>{t(name)}</button>)}
    </div>
    {all.length > FILTER_FROM && <input className="model-filter" type="text" value={filter} spellCheck={false} placeholder={t('筛选模型')} aria-label={t('筛选模型')} onChange={(event) => setFilter(event.target.value)} />}
    <div className="model-list" role="group" aria-label={t(listed ? '服务商提供的模型' : '常用模型')}>
      {shown.map((id) => <button key={id} type="button" data-model={id} title={id} aria-pressed={id === config.model} onClick={() => { if (id !== config.model) void ai.pickModel(id); onPicked() }}>
        <span>{id === AUTO_MODEL ? t('自动选择') : id}</span>{id === config.model && <Check aria-hidden="true" />}
      </button>)}
      {shown.length === 0 && <p>{t('没有匹配的模型')}</p>}
    </div>
    {canFetch && <button type="button" className="model-refresh" disabled={ai.modelsBusy} onClick={() => void ai.fetchModels()}><RefreshCw aria-hidden="true" />{t(ai.modelsBusy ? '正在获取…' : '刷新模型列表')}</button>}
  </>
}

/**
 * The button in the question box that names the model and its thinking effort, and the panel above it: a slider
 * for the effort, and behind the model's name the list to change it. A choice counts from the next question on.
 */
export function ModelMenu({ workspace: w }: { workspace: DocumentWorkspace }) {
  const { ai } = w
  const t = (text: string) => w.settings.language === 'en-US' && english[text] || w.t(text)
  const [view, setView] = useState<'effort' | 'models' | null>(null)
  const root = useRef<HTMLDivElement>(null)
  const button = useRef<HTMLButtonElement>(null)
  const open = view !== null && !ai.busy
  useEffect(() => {
    if (!open) return
    const closeOutside = (event: PointerEvent) => { if (!root.current?.contains(event.target as Node)) setView(null) }
    window.addEventListener('pointerdown', closeOutside, true)
    return () => window.removeEventListener('pointerdown', closeOutside, true)
  }, [open])
  useEffect(() => { if (ai.busy) setView(null) }, [ai.busy])
  const model = ai.config.model === AUTO_MODEL ? t('自动选择') : ai.config.model
  const effort = t(levels.find(([id]) => id === ai.effort)?.[1] ?? '默认')
  return <div ref={root} className="model-menu" onKeyDown={(event) => { if (open && event.key === 'Escape' && !isImeKey(event)) { event.stopPropagation(); setView(null); button.current?.focus() } }}>
    <button ref={button} type="button" className="model-button" disabled={ai.busy} aria-haspopup="dialog" aria-expanded={open} aria-label={`${t('模型与思考强度')}: ${model}, ${effort}`} title={model} onClick={() => setView(open ? null : 'effort')}>
      <span>{model}</span><em>{effort}</em><ChevronDown aria-hidden="true" />
    </button>
    {open && <div className="model-panel" role="dialog" aria-label={t('模型与思考强度')}>
      {view === 'effort' ? <>
        <div className="model-panel-head">
          <button type="button" className="model-panel-icon" disabled={!ai.effort} title={t('改回默认强度')} aria-label={t('改回默认强度')} onClick={() => ai.setEffort('')}><RotateCcw aria-hidden="true" /></button>
          <button type="button" className="model-panel-name" title={t('换模型')} onClick={() => setView('models')}><span>{model}</span><em>{effort}</em><ChevronRight aria-hidden="true" /></button>
        </div>
        <EffortSlider value={ai.effort} onChange={ai.setEffort} t={t} />
      </> : <>
        <div className="model-panel-head">
          <button type="button" className="model-panel-icon" autoFocus title={t('返回')} aria-label={t('返回')} onClick={() => setView('effort')}><ChevronLeft aria-hidden="true" /></button>
          <strong>{t('换模型')}</strong>
        </div>
        <ModelList workspace={w} t={t} onPicked={() => setView('effort')} />
      </>}
    </div>}
  </div>
}
