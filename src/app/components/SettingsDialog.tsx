import { lazy, Suspense, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react'
import { X } from 'lucide-react'
import { ModalBackdrop } from './FocusTrap'
import type { Settings, SettingsHost } from '../useDocumentWorkspace'
import { MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE, zoomedFontSize } from '../textZoom'
import { translateStatus, type Language } from '../i18n'
import { readingStyles, type ReadingStyle } from '../../features/reading/styles'
// The diagrams page brings the looks with it, so it loads when the page is opened, not with the window.
const DiagramSettings = lazy(() => import('./DiagramSettings').then((module) => ({ default: module.DiagramSettings })))
// Phone viewing's page (T142) brings its commands and its text with it.
const RemoteSettings = lazy(() => import('./RemoteSettings').then((module) => ({ default: module.RemoteSettings })))
import { chatModels, modelChoices, providerHasKey, providersOf, validModel, validProviderId, type AiApi, type AiProvider } from '../../features/ai/client'
import { aiPresets, apiLabels, baseUrlHints, freeProviderId } from '../../features/ai/presets'
import { codeColorIds, codeColorLabels, codePalette, noCustomCodeColors, syntaxRoleLabels, withCustomColor, type CodeColors, type CustomCodeColors } from '../../features/reading/codeColors'
import type { SyntaxRole } from '../../core/markdown/syntaxRoleNames'
import { LayoutGallery, StyleGallery } from './StyleGallery'
import { layouts, quoteStyles } from '../../features/reading/layouts'
import { FontPicker } from './FontPicker'
import { ColorPalette } from './ColorPalette'
import { Row, Segmented, ToggleRow } from './settingsControls'
import { editorWidthOptions, lineHeightOptions } from '../readingSettings'

type Update = (patch: Partial<Settings>) => void

const codeSample: readonly (readonly (readonly [SyntaxRole | null, string])[])[] = [
  [['keyword', 'const '], ['definition', 'total'], ['operator', ' = '], ['function', 'sum'], [null, '('], ['variable', 'items'], [null, ') '], ['comment', '// 合计']],
  [['keyword', 'if '], [null, '('], ['variable', 'user'], [null, '.'], ['property', 'name'], ['operator', ' === '], ['string', '"mino"'], [null, ') '], ['keyword', 'return '], ['number', '42']],
]

/** Each scheme drawn on the current paper's code background, with the colors the page would get. */
function CodeColorsPicker({ style, value, custom, onChange, t }: { style: ReadingStyle; value: CodeColors; custom: CustomCodeColors; onChange: (value: CodeColors) => void; t: (text: string) => string }) {
  return <div className="code-colors" role="group" aria-label={t('代码配色')}>
    {codeColorIds.map((id) => {
      const palette = codePalette(id, style, custom)
      return <button key={id} type="button" aria-pressed={value === id} title={t(codeColorLabels[id].note)} onClick={() => onChange(id)}>
        <pre aria-hidden="true">{codeSample.map((line, row) => <span key={row}>{line.map(([role, text], index) => <span key={index} style={role ? { color: palette[role] } : undefined}>{text}</span>)}{'\n'}</span>)}</pre>
        <span>{t(codeColorLabels[id].name)}</span>
      </button>
    })}
  </div>
}

/** A longer sample for the editor of custom colors: every role appears at least once. */
const customSample: readonly (readonly (readonly [SyntaxRole | null, string])[])[] = [
  [['comment', '// 合计超过上限时返回空']],
  [['meta', '@cached']],
  [['keyword', 'function '], ['function', 'total'], [null, '('], ['variable', 'items'], [null, ': '], ['type', 'Item'], [null, '[]): '], ['type', 'number'], [null, ' {']],
  [[null, '  '], ['keyword', 'const '], ['definition', 'sum'], ['operator', ' = '], ['variable', 'items'], [null, '.'], ['function', 'reduce'], [null, '(('], ['variable', 'a'], [null, ', '], ['variable', 'b'], [null, ') '], ['operator', '=> '], ['variable', 'a'], ['operator', ' + '], ['variable', 'b'], [null, '.'], ['property', 'price'], [null, ', '], ['number', '0'], [null, ')']],
  [[null, '  '], ['atom', 'console'], [null, '.'], ['function', 'log'], [null, '('], ['string', '"sum"'], [null, ', '], ['variable', 'sum'], [null, ')']],
  [[null, '  '], ['keyword', 'return '], ['variable', 'sum'], ['operator', ' > '], ['number', '100'], ['operator', ' ? '], ['atom', 'null'], ['operator', ' : '], ['variable', 'sum'], ['invalid', ' ??']],
  [[null, '}']],
  [['heading', '# 标题']],
]


/**
 * The user's own colors (T111). The colors edited are those of the kind of style in use, day or night, since one
 * color cannot suit both. A role is picked in the sample or in the list, and mixed with the red, green and blue
 * sliders of the palette. While a slider moves the color is held here and reaches the settings a moment later:
 * a settings change renders the whole workspace, which is too much for every step of a drag.
 */
function CustomCodeColorsEditor({ style, custom, onChange, t }: { style: ReadingStyle; custom: CustomCodeColors; onChange: (value: CustomCodeColors) => void; t: (text: string) => string }) {
  const [source, setSource] = useState<CodeColors>('auto')
  const [role, setRole] = useState<SyntaxRole>('keyword')
  const [draft, setDraft] = useState<{ role: SyntaxRole; dark: boolean; color: string } | null>(null)
  const timer = useRef<number | undefined>(undefined)
  const latest = useRef({ custom, onChange })
  latest.current = { custom, onChange }
  useEffect(() => () => window.clearTimeout(timer.current), [])

  const saved = codePalette('custom', style, custom)
  const live = draft && draft.dark === style.dark ? draft : null
  const palette = live ? { ...saved, [live.role]: live.color } : saved
  const half = (style.dark ? custom.night : custom.day) ?? {}
  const changed = Object.keys(half).length > 0 || live !== null
  const color = palette[role]
  const label = syntaxRoleLabels.find(([id]) => id === role)?.[1] ?? ''

  const commit = (target: SyntaxRole, dark: boolean, value: string | null) => {
    window.clearTimeout(timer.current)
    latest.current.onChange(withCustomColor(latest.current.custom, dark, target, value))
    setDraft(null)
  }
  /** Shows the color at once and saves it when the slider rests. */
  const mix = (value: string) => {
    const dark = style.dark
    setDraft({ role, dark, color: value })
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => commit(role, dark, value), 160)
  }
  const pick = (next: SyntaxRole) => {
    if (live) commit(live.role, live.dark, live.color)
    setRole(next)
  }
  const replaceHalf = (colors: Partial<Record<SyntaxRole, string>>) => {
    window.clearTimeout(timer.current)
    setDraft(null)
    onChange(style.dark ? { day: { ...custom.day }, night: colors } : { day: colors, night: { ...custom.night } })
  }
  // Colors worth one click: those of the ready-made schemes on this paper.
  const quick = [...new Set((['auto', 'one', 'github', 'gruvbox', 'tokyo'] as const).flatMap((id) => Object.values(codePalette(id, style))))].slice(0, 24)

  return <div className="code-custom">
    <p className="settings-note">{t(style.dark ? '正在设置夜间风格下的颜色；白天的风格另有一套，换到白天的风格后设置。' : '正在设置白天风格下的颜色；夜间的风格另有一套，换到夜间的风格后设置。')} {t('点样例里的代码或下面的名称选一种记号，再用调色板调它的颜色。')}</p>
    <pre className="code-custom-sample" aria-label={t('配色预览')}>{customSample.map((line, row) => <span key={row}>{line.map(([tokenRole, text], index) => tokenRole
      ? <span key={index} className={tokenRole === role ? 'is-picked' : undefined} style={{ color: palette[tokenRole] }} onClick={() => pick(tokenRole)}>{text}</span>
      : <span key={index}>{text}</span>)}{'\n'}</span>)}</pre>
    <div className="code-custom-roles" role="group" aria-label={t('记号种类')}>
      {syntaxRoleLabels.map(([id, name]) => <button key={id} type="button" aria-pressed={id === role} onClick={() => pick(id)}>
        <i style={{ background: palette[id] }} /><span>{t(name)}</span>{Object.hasOwn(half, id) && <b aria-label={t('已修改')} title={t('已修改')} />}
      </button>)}
    </div>
    <ColorPalette t={t} label={t(label)} color={color} canReset={Object.hasOwn(half, role) || live !== null} quick={quick} onMix={mix} onCommit={(value) => commit(role, style.dark, value)} />
    <div className="code-custom-actions">
      <label>{t('从一套配色开始')}<select value={source} onChange={(event) => setSource(event.target.value as CodeColors)}>{codeColorIds.filter((id) => id !== 'custom').map((id) => <option key={id} value={id}>{t(codeColorLabels[id].name)}</option>)}</select></label>
      <button type="button" onClick={() => replaceHalf(source === 'auto' ? {} : codePalette(source, style))}>{t('套用')}</button>
      <button type="button" disabled={!changed} onClick={() => replaceHalf({})}>{t('全部恢复默认')}</button>
    </div>
  </div>
}

function isLoopback(baseUrl: string): boolean {
  try { return ['127.0.0.1', 'localhost', '[::1]'].includes(new URL(baseUrl).hostname) } catch { return false }
}

/** One provider's key: whether it is stored, and a field to save or remove it. The key itself is never read back. */
function KeyRow({ workspace: w, provider, name }: { workspace: SettingsHost; provider: AiProvider; name: string }) {
  const { ai, t } = w
  const [key, setKey] = useState('')
  const saved = providerHasKey(ai.config, provider)
  const label = t(name)
  const save = () => { const value = key.trim(); if (value) void ai.setKey(value, provider).then((done) => { if (done) setKey('') }) }
  return <div className="settings-row"><span>{label}{provider === ai.config.provider && <em className="settings-badge">{t('当前使用')}</em>}<small className="settings-key-status" data-saved={saved}>{saved ? t('已保存') : t('未设置')}</small></span>
    <span className="settings-key"><input type="password" value={key} autoComplete="off" spellCheck={false} placeholder={saved ? '••••••••' : 'sk-…'} aria-label={`${label} ${t('API 密钥')}`} onChange={(event) => setKey(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter' && !event.nativeEvent.isComposing) { event.preventDefault(); save() } }} />
      <button type="button" disabled={!key.trim()} onClick={save}>{t('保存')}</button>
      <button type="button" disabled={!saved} onClick={() => void ai.clearKey(provider)}>{t('删除')}</button></span></div>
}

/**
 * The form that adds a provider of the user's own: from a known service, where only the key is left to enter, or
 * from any address that speaks one of the two protocols. The provider is written first and its key after it, so a
 * key is never stored for a provider that was refused.
 */
function AddProvider({ workspace: w, onDone }: { workspace: SettingsHost; onDone: () => void }) {
  const { ai, t } = w
  const taken = providersOf(ai.config).map((provider) => provider.id)
  const [preset, setPreset] = useState('')
  const [id, setId] = useState(() => freeProviderId('my-api', taken))
  const [name, setName] = useState('')
  const [baseUrl, setBaseUrl] = useState('')
  const [api, setApi] = useState<AiApi>('openai')
  const [model, setModel] = useState('')
  const [key, setKey] = useState('')
  const [busy, setBusy] = useState(false)
  const choose = (value: string) => {
    setPreset(value)
    const picked = aiPresets.find((item) => item.id === value)
    if (!picked) { setId(freeProviderId('my-api', taken)); setName(''); setBaseUrl(''); setApi('openai'); setModel(''); return }
    setId(freeProviderId(picked.id, taken)); setName(picked.name); setBaseUrl(picked.baseUrl); setApi(picked.api); setModel(picked.model)
  }
  const problem = !validProviderId(id.trim()) ? t('标识只能用小写字母、数字和连字符，以字母开头') : taken.includes(id.trim()) ? t('这个标识已经有了') : !name.trim() ? t('请填写名称') : !/^https?:\/\//i.test(baseUrl.trim()) ? t('接口地址须以 https:// 开头；本机地址可用 http://') : !validModel(model.trim()) ? t('请填写模型名称') : null
  const add = async () => {
    if (problem || busy) return
    setBusy(true)
    const provider = id.trim()
    const added = await ai.addProvider({ id: provider, name: name.trim(), baseUrl: baseUrl.trim(), model: model.trim(), api })
    if (added && key.trim()) await ai.setKey(key.trim(), provider)
    setBusy(false)
    if (added) onDone()
  }
  return <div className="settings-add-provider">
    <label className="settings-row"><span>{t('从已知服务添加')}<small>{t('选一个，地址和协议自动填好；也可以选“自定义接口”全部自己填')}</small></span><select value={preset} onChange={(event) => choose(event.target.value)}><option value="">{t('自定义接口')}</option>{aiPresets.map((item) => <option key={item.id} value={item.id}>{t(item.name)}</option>)}</select></label>
    <label className="settings-row"><span>{t('名称')}</span><input type="text" value={name} spellCheck={false} placeholder={t('例如：公司网关')} onChange={(event) => setName(event.target.value)} /></label>
    <label className="settings-row"><span>{t('标识')}<small>{t('小写字母、数字和连字符；密钥按它存入钥匙串，添加后不能改')}</small></span><input type="text" value={id} spellCheck={false} onChange={(event) => setId(event.target.value)} /></label>
    <Row title={t('接口协议')} note={t('多数服务是 OpenAI 兼容；Claude 和少数网关用 Anthropic')}><Segmented t={t} value={api} onChange={setApi} options={apiLabels} /></Row>
    <label className="settings-row"><span>{t('接口地址')}<small>{t('须以 https:// 开头；本机地址可用 http://')}</small></span><input type="url" value={baseUrl} spellCheck={false} placeholder={baseUrlHints[api]} onChange={(event) => setBaseUrl(event.target.value)} /></label>
    <label className="settings-row"><span>{t('模型')}<small>{t('先填一个能用的；添加后可以获取模型列表再选')}</small></span><input type="text" value={model} spellCheck={false} onChange={(event) => setModel(event.target.value)} /></label>
    <label className="settings-row"><span>{t('API 密钥')}<small>{t('可以稍后再填；本机服务不需要')}</small></span><input type="password" value={key} autoComplete="off" spellCheck={false} placeholder="sk-…" onChange={(event) => setKey(event.target.value)} /></label>
    <div className="settings-actions">{problem && <span className="settings-add-problem">{problem}</span>}<button type="button" onClick={onDone}>{t('取消')}</button><button type="button" className="primary" disabled={problem !== null || busy} onClick={() => void add()}>{t('添加服务商')}</button></div>
  </div>
}

/** The AI page (T70, T73): off by default; keys go to the macOS Keychain and are never shown again. */
function AiSettings({ workspace: w }: { workspace: SettingsHost }) {
  const { ai, settings, t } = w
  const { config } = ai
  const [baseUrl, setBaseUrl] = useState(config.baseUrl)
  const [model, setModel] = useState(config.model)
  const [adding, setAdding] = useState(false)
  const [synced, setSynced] = useState(`${config.provider}|${config.baseUrl}|${config.model}`)
  // Another window or a provider switch changed the saved values: show those.
  if (synced !== `${config.provider}|${config.baseUrl}|${config.model}`) { setSynced(`${config.provider}|${config.baseUrl}|${config.model}`); setBaseUrl(config.baseUrl); setModel(config.model) }
  if (!ai.available) return <p className="settings-note">{t('AI 功能只在桌面应用中可用。')}</p>
  const changed = baseUrl.trim() !== config.baseUrl || model.trim() !== config.model
  const save = () => void ai.saveConfig({ baseUrl: baseUrl.trim(), model: model.trim() })
  const suggested = modelChoices(config.provider)
  const providers = providersOf(config)
  const current = providers.find((provider) => provider.id === config.provider)
  // The fixed services have one address and one protocol each; everything else is the user's to set.
  const fixed = config.provider === 'deepseek' || config.provider === 'openai' || config.provider === 'anthropic'
  const api: AiApi = config.api ?? 'openai'
  const listed = ai.fetchedModels && chatModels(ai.fetchedModels)
  const fetched = (listed ?? []).filter((id) => !suggested.includes(id))
  // Fetching is a network request, so it needs what a question needs: AI switched on and a key (a local service needs none).
  const blocked = !config.enabled || !config.consented ? t('开启 AI 功能后才能获取') : !config.hasKey && !isLoopback(config.baseUrl) ? t('请先保存当前服务商的密钥') : null
  const modelsStatus = blocked ?? (ai.modelsBusy ? t('正在获取…') : ai.modelsError ? translateStatus(ai.modelsError, settings.language) : listed ? `${t('已获取模型：')}${listed.length}` : t('向当前服务商查询可用的模型，只发送密钥，不发送文档'))
  return <>
    {/* Changing where requests go asks for consent again; until it is given, the switch reads off. */}
    <ToggleRow title={t('开启 AI 功能')} note={config.enabled && !config.consented ? t('服务地址变了，需要重新确认：点开关再次同意后才会发出请求。') : t('默认关闭。关闭时 Mino 不发出任何网络请求。')} checked={config.enabled && config.consented} onChange={(checked) => ai.setEnabled(checked)} />
    <Row title={t('服务商')} note={t('提问时使用的服务；各服务商的模型和密钥分别记住')}><Segmented className="settings-segmented settings-providers" t={t} value={config.provider} onChange={(value: AiProvider) => void ai.saveConfig({ provider: value })} options={providers.map((provider) => [provider.id, provider.name] as const)} /></Row>
    <div className="settings-model-tools"><span>{current?.own ? t('这是你添加的服务商；删除时它的密钥一并删除') : t('可以添加任意数量的服务商：已知服务，或任何 OpenAI 兼容、Anthropic 协议的接口')}</span>
      {current?.own && <button type="button" onClick={() => void ai.removeProvider(config.provider)}>{t('删除此服务商')}</button>}
      <button type="button" aria-expanded={adding} onClick={() => setAdding(!adding)}>{t('添加服务商…')}</button></div>
    {adding && <AddProvider workspace={w} onDone={() => setAdding(false)} />}
    {!fixed && <Row title={t('接口协议')} note={t('多数服务是 OpenAI 兼容；Claude 和少数网关用 Anthropic')}><Segmented t={t} value={api} onChange={(value: AiApi) => void ai.saveConfig({ api: value })} options={apiLabels} /></Row>}
    <label className="settings-row"><span>{t('接口地址')}<small>{t('须以 https:// 开头；本机地址可用 http://')}</small></span><input type="url" value={baseUrl} spellCheck={false} disabled={fixed} placeholder={baseUrlHints[api]} onChange={(event) => setBaseUrl(event.target.value)} /></label>
    <div className="settings-row"><span>{t('模型')}<small>{t('从列表选择，或输入任意模型名后按回车')}</small></span>
      <span className="settings-key settings-model">
        <input type="text" value={model} spellCheck={false} aria-label={t('模型')} onChange={(event) => setModel(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter' && !event.nativeEvent.isComposing && model.trim()) { event.preventDefault(); save() } }} />
        <select aria-label={t('选择模型')} value={suggested.includes(config.model) || fetched.includes(config.model) ? config.model : ''} onChange={(event) => { if (event.target.value) void ai.pickModel(event.target.value) }}>
          <option value="">{t('选择模型…')}</option>
          {suggested.length > 0 && <optgroup label={t('常用模型')}>{suggested.map((id) => <option key={id} value={id}>{id}</option>)}</optgroup>}
          {fetched.length > 0 && <optgroup label={t('服务商提供的模型')}>{fetched.map((id) => <option key={id} value={id}>{id}</option>)}</optgroup>}
        </select>
      </span></div>
    <div className="settings-model-tools"><span role={ai.modelsError && !blocked ? 'alert' : 'status'} data-error={Boolean(ai.modelsError) && !blocked && !ai.modelsBusy}>{modelsStatus}</span><button type="button" disabled={blocked !== null || ai.modelsBusy} title={blocked ?? undefined} onClick={() => void ai.fetchModels()}>{t('获取模型列表')}</button></div>
    {changed && <div className="settings-actions"><button type="button" onClick={() => { setBaseUrl(config.baseUrl); setModel(config.model) }}>{t('取消')}</button><button type="button" className="primary" onClick={save}>{t('保存')}</button></div>}
    <div className="settings-section-heading"><strong>{t('API 密钥')}</strong><small>{t('每个服务商的密钥分开保存在 macOS 钥匙串中，不写入设置文件，保存后不会再次显示')}</small></div>
    {providers.filter(({ id }) => id !== 'custom' || config.provider === 'custom' || providerHasKey(config, 'custom')).map(({ id, name }) => <KeyRow key={id} workspace={w} provider={id} name={name} />)}
    <p className="settings-note">{t('提问时，当前文档的标题和正文、你的问题和本次对话会发送到当前选中的服务商；图片和其他文件不会发送。')}</p>
  </>
}

/** How much of the dialog must stay inside the window, so its title can always be reached again. */
const DRAG_KEEP = 96

/**
 * Lets the dialog be dragged by its title (T112), so the document behind it can be watched while a setting changes.
 * The offset is written straight to the element: a drag must not render the dialog on every step. Once moved, the
 * dimming behind the dialog is lifted; a double click on the title puts it back in the middle.
 */
function useDialogDrag(open: boolean) {
  const dialog = useRef<HTMLElement | null>(null)
  const offset = useRef({ x: 0, y: 0 })
  const [moved, setMoved] = useState(false)
  useEffect(() => { if (!open) { offset.current = { x: 0, y: 0 }; setMoved(false) } }, [open])
  const place = (x: number, y: number) => {
    const element = dialog.current
    if (!element) return
    // The resting place is the middle of the window, so the limits follow from the two sizes.
    const reachX = (window.innerWidth + element.offsetWidth) / 2 - DRAG_KEEP
    const top = (window.innerHeight - element.offsetHeight) / 2
    offset.current = { x: Math.max(-reachX, Math.min(reachX, x)), y: Math.max(-top, Math.min(window.innerHeight - top - DRAG_KEEP, y)) }
    element.style.transform = offset.current.x || offset.current.y ? `translate(${offset.current.x}px, ${offset.current.y}px)` : ''
  }
  const onPointerDown = (event: ReactPointerEvent<HTMLElement>) => {
    if (event.button !== 0 || (event.target as HTMLElement).closest('button')) return
    const handle = event.currentTarget
    const start = { x: event.clientX - offset.current.x, y: event.clientY - offset.current.y }
    handle.setPointerCapture(event.pointerId)
    const move = (next: PointerEvent) => { place(next.clientX - start.x, next.clientY - start.y); setMoved(true) }
    const end = () => { handle.removeEventListener('pointermove', move); handle.removeEventListener('pointerup', end); handle.removeEventListener('pointercancel', end) }
    handle.addEventListener('pointermove', move)
    handle.addEventListener('pointerup', end)
    handle.addEventListener('pointercancel', end)
    event.preventDefault()
  }
  const reset = () => { place(0, 0); setMoved(false) }
  return { dialog, moved, onPointerDown, reset }
}

/** Makes Mino the app the Finder opens `.md` and `.markdown` files with; macOS keeps the choice, not the settings. */
function DefaultAppRow({ workspace: w }: { workspace: SettingsHost }) {
  const { defaultApp, t } = w
  const { state, busy, error, check, claim } = defaultApp
  useEffect(() => {
    check()
    // The choice may be made in the system's settings, as it always is on Windows; ask again when the user comes back.
    window.addEventListener('focus', check)
    return () => window.removeEventListener('focus', check)
  }, [])
  const note = error === 'NOT_BUNDLED' ? t('开发版本不能设为默认应用，请在安装到“应用程序”的 Mino 里设置')
    : error ? t('macOS 没有接受这次设置；也可以在 Finder 里选中一个 .md 文件，用“显示简介”的“打开方式”修改')
    : state?.isDefault ? t('双击 .md 和 .markdown 文件会用 Mino 打开')
    : state?.current ? `${t('现在用这个应用打开：')}${state.current}`
    : t('让 Finder 双击 .md 和 .markdown 文件时用 Mino 打开')
  return <Row title={t('默认打开 Markdown 文件')} note={note}>
    <span className="settings-key">{state?.isDefault
      ? <small className="settings-key-status" data-saved="true">{t('已是默认应用')}</small>
      : <button type="button" disabled={busy || state === null} onClick={claim}>{t('设为默认应用')}</button>}</span>
  </Row>
}

/**
 * The settings pages. Over a document they are a dialog; with `windowed` they fill the settings window (T113),
 * which has the system's title bar and close button, so the dialog's own title and backdrop are left out.
 */
export function SettingsDialog({ workspace: w, windowed = false, documentKind }: { workspace: SettingsHost; windowed?: boolean; documentKind?: string }) {
  const { updateSettings, setSettingsOpen, setSettingsTab, settings, settingsOpen, settingsTab, style: active, t } = w
  const drag = useDialogDrag(settingsOpen && !windowed)
  if (!settingsOpen) return null
  const update: Update = updateSettings
  const following = settings.theme === 'system'
  const frame = (pages: ReactNode) => windowed
    ? <main className="settings-dialog settings-window" aria-label={t('设置')}>{pages}</main>
    : <ModalBackdrop className={drag.moved ? 'settings-backdrop is-moved' : 'settings-backdrop'} onClose={() => setSettingsOpen(false)}>
      <section ref={drag.dialog} className="settings-dialog" role="dialog" aria-modal="true" aria-label={t('设置')}>
        <header className="settings-title" title={t('拖动标题可以移开对话框，双击回到中间')} onPointerDown={drag.onPointerDown} onDoubleClick={(event) => { if (!(event.target as HTMLElement).closest('button')) drag.reset() }}><div><h2>{t('设置')}</h2><p>{t('自定义阅读、写作和工作区')}</p></div><button type="button" aria-label={t('关闭设置')} onClick={() => setSettingsOpen(false)}><X aria-hidden="true" /></button></header>
        {pages}
      </section>
    </ModalBackdrop>
  return frame(<>
      <nav className="settings-tabs" aria-label={t('设置分类')}>
        {([['appearance', '外观'], ['code', '代码配色'], ['diagrams', '图表'], ['typography', '排版'], ['reading', '阅读与导出'], ['workspace', '工作区'], ['ai', 'AI'], ['remote', '手机查看']] as const).map(([key, label]) => <button key={key} type="button" aria-current={settingsTab === key ? 'page' : undefined} onClick={() => setSettingsTab(key)}>{t(label)}</button>)}
      </nav>
      <div className="settings-content">
        {settingsTab === 'appearance' && <>
          <label className="settings-row"><span>{t('界面语言')}<small>{t('菜单、按钮和提示使用的语言')}</small></span><select value={settings.language} onChange={(event) => update({ language: event.target.value as Language })}><option value="zh-CN">中文</option><option value="en-US">English</option></select></label>
          <ToggleRow title={t('跟随系统外观')} note={t('白天和夜间各用一种风格，随 macOS 外观切换')} checked={following} onChange={(checked) => update(checked ? { theme: 'system' } : { theme: active.id })} />
          {following && <div className="settings-pair">
            <label>{t('白天')}<select value={settings.dayTheme} onChange={(event) => update({ dayTheme: event.target.value as Settings['dayTheme'] })}>{readingStyles.filter((style) => !style.dark).map((style) => <option key={style.id} value={style.id}>{t(style.name)}</option>)}</select></label>
            <label>{t('夜间')}<select value={settings.nightTheme} onChange={(event) => update({ nightTheme: event.target.value as Settings['nightTheme'] })}>{readingStyles.filter((style) => style.dark).map((style) => <option key={style.id} value={style.id}>{t(style.name)}</option>)}</select></label>
          </div>}
          <div className="settings-section-heading"><strong>{t('阅读风格')}</strong><small>{t('窗口和标题栏带一点纸张的色调，颜色主要在纸面和标题上')}</small></div>
          <StyleGallery workspace={w} />
          {active.texture && <Row title={t('纸张纹理')} note={t('纸面纤维、压纹和做旧的明显程度')}><input type="range" aria-label={t('纸张纹理')} min={0} max={100} step={10} value={settings.textureStrength} onChange={(event) => update({ textureStrength: Number(event.target.value) })} /></Row>}
          {!active.texture && <Row title={t('纸面图案')} note={t('很淡的方格或点阵，像笔记本的内页；打印时没有')}><Segmented t={t} value={settings.paperPattern} onChange={(value) => update({ paperPattern: value })} options={[['none', '无'], ['grid', '方格'], ['dots', '点阵']]} /></Row>}
          <div className="settings-section-heading"><strong>{t('版式')}</strong><small>{t('标题、编号、引用和分隔线的排法，与纸张分开选择；导出也用这里的选择')}</small></div>
          <LayoutGallery workspace={w} />
          <p className="settings-note">{t(layouts.find((layout) => layout.id === settings.layout)?.note ?? layouts[0].note)}</p>
        </>}
        {settingsTab === 'code' && <>
          <div className="settings-section-heading is-first"><strong>{t('代码配色')}</strong><small>{t('代码块和源码文件里各种记号的颜色；底色始终是纸张的，颜色会按纸张调到看得清，导出也用这里的选择')}</small></div>
          <CodeColorsPicker style={active} value={settings.codeColors} custom={settings.codeCustomColors ?? noCustomCodeColors} onChange={(codeColors) => update({ codeColors })} t={t} />
          <p className="settings-note">{t(codeColorLabels[settings.codeColors]?.note ?? codeColorLabels.auto.note)}</p>
          {settings.codeColors === 'custom' && <CustomCodeColorsEditor style={active} custom={settings.codeCustomColors ?? noCustomCodeColors} onChange={(codeCustomColors) => update({ codeCustomColors })} t={t} />}
        </>}
        {settingsTab === 'diagrams' && <>
          <Suspense fallback={null}><DiagramSettings workspace={w} /></Suspense>
          <div className="settings-section-heading"><strong>{t('图标与批注')}</strong><small>{t('写在 Mermaid 流程图的代码里；图标随应用提供，离线可用')}</small></div>
          <ul className="settings-syntax">
            <li><code>{'A[:database: 保存]'}</code><span>{t('节点文字里的图标：两个冒号之间写 Lucide 图标的英文名')}</span></li>
            <li><code>{'s@{ icon: "lucide:star" }'}</code><span>{t('单独的图标；加 form: "square" 带方框，加 label 带文字')}</span></li>
            <li><code>{'tip@{ shape: cloud, label: "小技巧" }'}</code><span>{t('批注：cloud 是云形，bang 是爆炸形，text 只有文字；手绘风格下用彩色笔写，略微倾斜')}</span></li>
          </ul>
        </>}
        {settingsTab === 'typography' && <>
          <div className="settings-section-heading"><strong>{t('字体')}</strong><small>{t('中文和西文分开选择；随应用提供的字体离线可用')}</small></div>
          <FontPicker workspace={w} documentKind={documentKind} />
          <Row title={t('字号')} note={t('正文大小，标题按比例调整')}><div className="settings-stepper"><button type="button" aria-label={t('缩小字号')} disabled={settings.editorFontSize <= MIN_EDITOR_FONT_SIZE} onClick={() => update({ editorFontSize: zoomedFontSize(settings.editorFontSize, 'zoom-out') })}>−</button><output>{settings.editorFontSize} px</output><button type="button" aria-label={t('增大字号')} disabled={settings.editorFontSize >= MAX_EDITOR_FONT_SIZE} onClick={() => update({ editorFontSize: zoomedFontSize(settings.editorFontSize, 'zoom-in') })}>+</button></div></Row>
          <Row title={t('行距')}><Segmented t={t} value={settings.editorLineHeight} onChange={(value) => update({ editorLineHeight: value })} options={lineHeightOptions} /></Row>
          <Row title={t('段间距')}><Segmented t={t} value={settings.paragraphSpacing} onChange={(value) => update({ paragraphSpacing: value })} options={[['compact', '紧凑'], ['standard', '标准'], ['relaxed', '宽松']]} /></Row>
          <Row title={t('行宽')} note={t('页面视图中每行大约容纳的汉字数')}><Segmented t={t} value={settings.measure} onChange={(value) => update({ measure: value })} options={[['30', '30 字'], ['36', '36 字'], ['42', '42 字'], ['unlimited', '不限']]} /></Row>
          <Row title={t('西文排版')} note={t('以西文为主的文档自动两端对齐、按音节断词，并使用较小的行高和行宽')}><Segmented t={t} value={settings.latinLayout} onChange={(value) => update({ latinLayout: value })} options={[['auto', '自动'], ['off', '关闭']]} /></Row>
          <Row title={t('对齐')}><Segmented t={t} value={settings.textAlign} onChange={(value) => update({ textAlign: value })} options={[['left', '左对齐'], ['justify', '两端对齐']]} /></Row>
          <Row title={t('首行缩进')} note={t('只作用于正文段落')}><Segmented t={t} value={settings.firstLineIndent} onChange={(value) => update({ firstLineIndent: value })} options={[[false, '无'], [true, '2 字']]} /></Row>
          <Row title={t('中文强调')} note={t('*强调* 在中文文档里的样子；西文文档始终用斜体')}><Segmented t={t} value={settings.cjkEmphasis} onChange={(value) => update({ cjkEmphasis: value })} options={[['italic', '倾斜'], ['kai', '楷体'], ['dot', '着重号']]} /></Row>
          <Row title={t('引用')} note={t('“随风格”由纸张和版式决定；其余三种在任何纸张和版式下都一样')}><Segmented t={t} value={settings.quoteStyle} onChange={(value) => update({ quoteStyle: value })} options={quoteStyles} /></Row>
          <Row title={t('表格')} note={t('只含数字的列自动右对齐，不改动文档')}><Segmented t={t} value={settings.tableStyle} onChange={(value) => update({ tableStyle: value })} options={[['three-line', '三线表'], ['grid', '全框线'], ['rounded', '圆角框']]} /></Row>
          <div className="settings-preview mino-doc"><p>{t('清晰的文字和合适的间距，让注意力留在内容上。好的排版让眼睛在行与行之间自然移动，读长文也不觉得累。')}</p><p>{t('English words mix in with 中文 naturally.')}</p></div>
        </>}
        {settingsTab === 'reading' && <>
          <div className="settings-section-heading"><strong>{t('阅读')}</strong></div>
          <ToggleRow title={t('打开文件时进入阅读模式')} note={t('新建、从草稿恢复和有未保存修改的文档直接编辑；⌘⇧R 切换')} checked={settings.openInReadingMode} onChange={(checked) => update({ openInReadingMode: checked })} />
          <Row title={t('正文显示模式')} note={t('页面像一张纸，宽屏铺满窗口')}><Segmented t={t} value={settings.editorWidth} onChange={(value) => update({ editorWidth: value })} options={editorWidthOptions} /></Row>
          <ToggleRow title={t('专注模式')} note={t('编辑时只有正在写的段落清楚，其余淡化；阅读和导出不受影响')} checked={settings.focusMode} onChange={(checked) => update({ focusMode: checked })} />
          <ToggleRow title={t('显示图注')} note={t('在图片下方显示标题或替代文本，不改动文档')} checked={settings.imageCaptions} onChange={(checked) => update({ imageCaptions: checked })} />
          <ToggleRow title={t('夜间降低图片亮度')} note={t('夜间风格下图片亮度降到 90%')} checked={settings.imageDimming} onChange={(checked) => update({ imageDimming: checked })} />
          <div className="settings-section-heading"><strong>{t('导出 HTML 与 PDF')}</strong></div>
          <Row title={t('导出风格')}><Segmented t={t} value={settings.exportStyle} onChange={(value) => update({ exportStyle: value })} options={[['current', '当前风格'], ['plain', '简洁白底']]} /></Row>
          <Row title={t('打印底色')} note={t('只影响打印；导出 PDF 总是整页铺满导出风格的底色')}><Segmented t={t} value={settings.pdfMode} onChange={(value) => update({ pdfMode: value })} options={[['print', '打印友好'], ['screen', '与屏幕一致']]} /></Row>
          <Row title={t('纸型')}><Segmented t={t} value={settings.pageSize} onChange={(value) => update({ pageSize: value })} options={[['a4', 'A4'], ['letter', 'Letter']]} /></Row>
          <Row title={t('页边距')}><Segmented t={t} value={settings.pageMargin} onChange={(value) => update({ pageMargin: value })} options={[['narrow', '窄'], ['standard', '标准'], ['wide', '宽']]} /></Row>
        </>}
        {settingsTab === 'ai' && <AiSettings workspace={w} />}
        {settingsTab === 'remote' && <Suspense fallback={null}><RemoteSettings language={settings.language} /></Suspense>}
        {settingsTab === 'workspace' && <>
          <DefaultAppRow workspace={w} />
          <Row title={t('自动保存')} note={t('定时把已有文件的修改写回磁盘，新建文档仍需手动保存')}><div className="settings-segmented"><button type="button" aria-pressed={!settings.autoSave} onClick={() => update({ autoSave: false })}>{t('不自动保存')}</button>{[15, 30, 60, 120, 300].map((seconds) => <button key={seconds} type="button" aria-pressed={settings.autoSave && settings.autoSaveSeconds === seconds} onClick={() => update({ autoSave: true, autoSaveSeconds: seconds })}>{seconds < 60 ? `${seconds} ${t('秒')}` : `${seconds / 60} ${t('分钟')}`}</button>)}</div></Row>
          <ToggleRow title={t('恢复上次打开的文档')} note={t('启动时重新打开主窗口上次的标签；未保存的新文档仍从恢复草稿找回')} checked={settings.restoreSession} onChange={(checked) => update({ restoreSession: checked })} />
          <ToggleRow title={t('显示文件栏')} note={t('在左侧显示文件夹目录')} checked={settings.showSidebar} onChange={(checked) => update({ showSidebar: checked })} />
          <ToggleRow title={t('显示文件操作栏')} note={t('打开、新建、保存等按钮；也可从菜单栏使用这些功能')} checked={settings.showFileToolbar} onChange={(checked) => update({ showFileToolbar: checked })} />
        </>}
      </div>
  </>)
}
