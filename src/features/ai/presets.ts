import { AUTO_MODEL, type AiApi } from './client'

/**
 * Services a provider can be added from with one choice: the address, the protocol and a model to start with are
 * filled in, and only the key is left to enter. Each becomes an ordinary provider of the user's own, so every field
 * can still be changed. The starting model is a name the service keeps pointing at a current model, or `AUTO_MODEL`:
 * never a version, which would be out of date before long.
 * Loaded with the settings pages only.
 */
export type AiPreset = { id: string; name: string; baseUrl: string; api: AiApi; model: string; /** A service on this Mac, which needs no key. */ local?: boolean }

export const aiPresets: readonly AiPreset[] = [
  { id: 'gemini', name: 'Google Gemini', baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai', api: 'openai', model: 'gemini-flash-latest' },
  { id: 'grok', name: 'Grok (xAI)', baseUrl: 'https://api.x.ai/v1', api: 'openai', model: AUTO_MODEL },
  { id: 'mistral', name: 'Mistral', baseUrl: 'https://api.mistral.ai/v1', api: 'openai', model: 'mistral-large-latest' },
  { id: 'moonshot', name: 'Kimi（月之暗面）', baseUrl: 'https://api.moonshot.cn/v1', api: 'openai', model: AUTO_MODEL },
  { id: 'zhipu', name: '智谱 GLM', baseUrl: 'https://open.bigmodel.cn/api/paas/v4', api: 'openai', model: AUTO_MODEL },
  { id: 'qwen', name: '通义千问', baseUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1', api: 'openai', model: 'qwen-plus' },
  { id: 'doubao', name: '豆包 Doubao', baseUrl: 'https://ark.cn-beijing.volces.com/api/v3', api: 'openai', model: AUTO_MODEL },
  { id: 'minimax', name: 'MiniMax', baseUrl: 'https://api.minimaxi.com/v1', api: 'openai', model: AUTO_MODEL },
  { id: 'stepfun', name: '阶跃星辰 StepFun', baseUrl: 'https://api.stepfun.com/v1', api: 'openai', model: AUTO_MODEL },
  { id: 'qianfan', name: '百度千帆 Qianfan', baseUrl: 'https://qianfan.baidubce.com/v2', api: 'openai', model: AUTO_MODEL },
  { id: 'siliconflow', name: '硅基流动 SiliconFlow', baseUrl: 'https://api.siliconflow.cn/v1', api: 'openai', model: AUTO_MODEL },
  { id: 'openrouter', name: 'OpenRouter', baseUrl: 'https://openrouter.ai/api/v1', api: 'openai', model: 'openrouter/auto' },
  { id: 'groq', name: 'Groq', baseUrl: 'https://api.groq.com/openai/v1', api: 'openai', model: AUTO_MODEL },
  { id: 'ollama', name: 'Ollama（本机）', baseUrl: 'http://localhost:11434/v1', api: 'openai', model: AUTO_MODEL, local: true },
  { id: 'lm-studio', name: 'LM Studio（本机）', baseUrl: 'http://localhost:1234/v1', api: 'openai', model: AUTO_MODEL, local: true },
]

/** Where the address of each protocol ends, shown as the field's hint: the path after it is added by the app. */
export const baseUrlHints: Record<AiApi, string> = { openai: 'https://gateway.example/v1', anthropic: 'https://gateway.example' }
export const apiLabels: readonly (readonly [AiApi, string])[] = [['openai', 'OpenAI 兼容'], ['anthropic', 'Anthropic']]

/** An id for a new provider that is not taken: the wanted one, or it with a number after it. */
export function freeProviderId(wanted: string, taken: readonly string[]): string {
  if (!taken.includes(wanted)) return wanted
  for (let count = 2; ; count++) if (!taken.includes(`${wanted}-${count}`)) return `${wanted}-${count}`
}
