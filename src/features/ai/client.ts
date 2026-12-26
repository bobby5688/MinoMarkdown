import type { ChatMessage } from './prompts'

/**
 * The IPC the assistant needs, passed in by the workspace hook: feature modules do not import Tauri
 * themselves. `ai_chat` resolves when the stream has ended; text arrives through `ai-stream` events.
 */
export type AiTransport = {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>
  listen<T>(event: string, handler: (payload: T) => void): Promise<() => void>
}

/** `deepseek`, `openai`, `anthropic` (Claude), the single `custom` slot of earlier versions, or the id of a provider the user added. */
export type AiProvider = string
/** The wire protocol of a provider: OpenAI's chat completions, which most services speak, or Anthropic's messages. */
export type AiApi = 'openai' | 'anthropic'
/**
 * `hasKey` is about the selected provider; `keys` says which providers have a key stored. The keys themselves stay in
 * Rust. `customProviders` are the ones the user added, by id, with the name shown for each; `api` is the selected
 * provider's protocol. Both are left out by a configuration that has neither.
 */
export type AiConfig = { enabled: boolean; consented: boolean; provider: AiProvider; baseUrl: string; model: string; api?: AiApi; hasKey: boolean; keys: Record<AiProvider, boolean>; customProviders?: Record<string, string> }
/** What `ai_add_provider` takes; ai.rs checks every field again. */
export type NewAiProvider = { id: string; name: string; baseUrl: string; model: string; api: AiApi }
export type AiStreamEvent = { requestId: string; kind: 'delta' | 'done' | 'error'; text?: string; code?: string }
export type AiChat = { requestId: string; done: Promise<string> }

export const disabledConfig: AiConfig = { enabled: false, consented: false, provider: 'deepseek', baseUrl: 'https://api.deepseek.com/v1', model: 'deepseek-chat', hasKey: false, keys: { deepseek: false, openai: false, anthropic: false, custom: false } }
export const providerLabels: Record<AiProvider, string> = { deepseek: 'DeepSeek', openai: 'OpenAI', anthropic: 'Claude', custom: '自定义' }
/** The providers every configuration has; `providersOf` adds the user's own. */
export const providerIds = Object.keys(providerLabels) as AiProvider[]
/**
 * What is offered until the service has been asked for its own list, which then replaces this one (`modelChoices`).
 * A new model therefore needs no change here.
 */
export const suggestedModels: Record<AiProvider, readonly string[]> = { deepseek: ['deepseek-chat', 'deepseek-reasoner'], openai: ['gpt-6.2-sol', 'gpt-6.2-astra', 'gpt-6.1-sol', 'gpt-6.1-terra', 'gpt-6-luna', 'gpt-5.5', 'gpt-5.4', 'gpt-5.4-mini', 'gpt-5.4-nano', 'gpt-5.2', 'gpt-5.1', 'gpt-4.1', 'gpt-4.1-mini', 'gpt-4.1-nano', 'gpt-4o', 'gpt-4o-mini'], anthropic: ['claude-opus-5-6', 'claude-sonnet-5-6', 'claude-haiku-5-5', 'claude-fable-5-2'], custom: [] }

/** Every provider of a configuration, the built-in ones first, each with the name to show. */
export function providersOf(config: AiConfig): { id: AiProvider; name: string; own: boolean }[] {
  return [...providerIds.map((id) => ({ id, name: providerLabels[id], own: false })), ...Object.entries(config.customProviders ?? {}).map(([id, name]) => ({ id, name, own: true }))]
}

/** The same shape `valid_provider_id` in ai.rs accepts: lower-case words joined by hyphens, not a built-in name. */
export function validProviderId(id: string): boolean {
  return id.length <= 32 && /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/.test(id) && !providerIds.includes(id)
}

/** The same shape `valid_model` in ai.rs accepts. */
export function validModel(model: string): boolean {
  return /^[A-Za-z0-9._:/-]{1,100}$/.test(model)
}

/** Whether a provider has a key, also for a configuration from before keys were reported per provider. */
export function providerHasKey(config: AiConfig, provider: AiProvider): boolean {
  return config.keys?.[provider] ?? (provider === config.provider && config.hasKey)
}

/** Stands for a model not chosen yet: the first of the service's list takes its place. ai.rs sends no chat with it. */
export const AUTO_MODEL = 'auto-select'

/** Models a chat cannot use: what a service lists also has embeddings, speech, images and moderation. */
const notChat = /(?:^|[-/_.])(?:embed|embedding|tts|whisper|transcribe|dall-e|image|audio|realtime|moderation|babbage|davinci|search-preview|imagen|veo|lyria|banana|rerank|reranker|bge|ocr|asr|speech|video|aqa|cogview|cogvideox|seedream|seedance|flux)(?:$|[-/_.:\d])/i
/** OpenAI's models that answer only through its Responses API or are not for chat. Elsewhere `-pro` is an ordinary name. */
const notOpenAiChat = /-(?:pro|codex|deep-research|instruct|computer-use)(?:-|$)|^sora/

/** The models of a service's list that can answer a chat, without the dated copies of a model that is listed itself. */
export function chatModels(provider: AiProvider, ids: readonly string[]): string[] {
  return [...new Set(ids)].filter((id) => {
    const plain = id.replace(/-(?:\d{4}-\d{2}-\d{2}|\d{8})$/, '')
    return validModel(id) && !notChat.test(id) && !(provider === 'openai' && notOpenAiChat.test(id)) && (plain === id || !ids.includes(plain))
  })
}

/** The models to offer for a provider: what the service listed, or the built-in suggestions while there is no list. */
export function modelChoices(provider: AiProvider, fetched: readonly string[] | null = null): { ids: readonly string[]; listed: boolean } {
  const ids = chatModels(provider, fetched ?? [])
  return ids.length ? { ids, listed: true } : { ids: suggestedModels[provider] ?? [], listed: false }
}

/** A service on this Mac, which may be asked without a key. */
export function isLoopback(baseUrl: string): boolean {
  try { return ['127.0.0.1', 'localhost', '[::1]'].includes(new URL(baseUrl).hostname) } catch { return false }
}

/** The lists services gave, by provider and address, kept between runs so a new window offers them at once. */
export type ModelLists = Record<string, { ids: string[]; at: number }>
const LISTS_KEY = 'mino-ai-models'
/** A list older than this is asked for again when the models are next shown. */
export const MODELS_FRESH_MS = 6 * 60 * 60 * 1000

export function loadModelLists(): ModelLists {
  try {
    const entries = Object.entries(JSON.parse(localStorage.getItem(LISTS_KEY) ?? '{}') as ModelLists)
    return Object.fromEntries(entries.filter(([, list]) => Array.isArray(list?.ids) && list.ids.every((id) => typeof id === 'string') && typeof list.at === 'number'))
  } catch { return {} }
}
/** Adds one list to the stored ones, which another window may have changed meanwhile. */
export function saveModelList(source: string, ids: string[]): ModelLists {
  const lists = { ...loadModelLists(), [source]: { ids, at: Date.now() } }
  try { localStorage.setItem(LISTS_KEY, JSON.stringify(lists)) } catch { /* The lists then last for this window only. */ }
  return lists
}

/** How much a model thinks before it answers. Without one, the service's own default applies. */
export type AiEffort = 'low' | 'medium' | 'high'
const effortLevels: readonly string[] = ['low', 'medium', 'high'] satisfies AiEffort[]
const EFFORT_KEY = 'mino-ai-effort'

/** The efforts the user chose, by provider, address and model. */
export function loadEfforts(): Record<string, AiEffort> {
  try {
    return Object.fromEntries(Object.entries(JSON.parse(localStorage.getItem(EFFORT_KEY) ?? '{}') as Record<string, AiEffort>).filter(([, level]) => effortLevels.includes(level)))
  } catch { return {} }
}
export function saveEffort(model: string, level: AiEffort | ''): Record<string, AiEffort> {
  const { [model]: _, ...efforts } = loadEfforts()
  if (level) efforts[model] = level
  try { localStorage.setItem(EFFORT_KEY, JSON.stringify(efforts)) } catch { /* The choice then lasts for this window only. */ }
  return efforts
}

function errorCode(error: unknown): string {
  const code = error instanceof Error ? error.message : String(error)
  return /^[A-Z0-9_]{2,40}$/.test(code) ? code : 'AI_NETWORK'
}

function requestId(): string {
  return `r${Date.now().toString(36)}${crypto.randomUUID().replaceAll('-', '').slice(0, 16)}`
}

/** Routes stream events to the request they belong to and turns a streamed chat into a promise. */
export class AiClient {
  private readonly deltas = new Map<string, (text: string) => void>()

  constructor(private readonly transport: AiTransport) {}

  /** Starts listening for stream events; the returned function stops it. */
  listen(): Promise<() => void> {
    return this.transport.listen<AiStreamEvent>('ai-stream', (event) => {
      if (event.kind === 'delta' && typeof event.text === 'string') this.deltas.get(event.requestId)?.(event.text)
    })
  }

  /** Sends a chat. `onDelta` receives each piece of text; `done` resolves with the whole answer or rejects with an error code. */
  chat(messages: readonly ChatMessage[], onDelta: (text: string, whole: string) => void = () => undefined, effort?: AiEffort): AiChat {
    const id = requestId()
    let whole = ''
    this.deltas.set(id, (text) => { whole += text; onDelta(text, whole) })
    const done = this.transport.invoke<void>('ai_chat', { request: { requestId: id, messages, ...(effort && { effort }) } })
      // Events emitted just before the command returned may still be in the queue.
      .then(() => new Promise<void>((resolve) => setTimeout(resolve, 0)))
      .then(() => whole, (error: unknown) => { throw new Error(errorCode(error)) })
      .finally(() => { this.deltas.delete(id) })
    return { requestId: id, done }
  }

  /** Asks the selected provider which models it offers. Rejects with an error code. */
  listModels(): Promise<string[]> {
    return this.transport.invoke<unknown>('ai_list_models').then(
      (ids) => Array.isArray(ids) ? ids.filter((id): id is string => typeof id === 'string' && validModel(id)) : [],
      (error: unknown) => { throw new Error(errorCode(error)) },
    )
  }

  cancel(id: string): Promise<void> {
    return this.transport.invoke<void>('ai_cancel', { requestId: id }).catch(() => undefined)
  }
}
