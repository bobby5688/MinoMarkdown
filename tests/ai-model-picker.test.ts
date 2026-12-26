import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { ModelList } from '../src/app/components/ModelMenu'
import type { DocumentWorkspace } from '../src/app/useDocumentWorkspace'
import { disabledConfig, suggestedModels, type AiConfig } from '../src/features/ai/client'

/** What the model list of the drawer offers for a configuration and a fetched list. */
function offered(config: Partial<AiConfig>, fetchedModels: string[] | null = null) {
  const ai = { config: { ...disabledConfig, enabled: true, consented: true, hasKey: true, ...config }, fetchedModels, modelsBusy: false }
  const t = (text: string) => text
  const html = renderToStaticMarkup(createElement(ModelList, { workspace: { ai } as unknown as DocumentWorkspace, t, onPicked: () => undefined }))
  const values = (name: string) => [...html.matchAll(new RegExp(`data-${name}="([^"]*)"`, 'g'))].map((match) => match[1])
  return { providers: values('provider'), models: values('model'), refresh: html.includes('刷新模型列表') }
}

describe('the provider and model lists of the AI drawer', () => {
  it('offers every provider, the user’s own too, and the old custom slot only while it is selected', () => {
    const own = { customProviders: { 'my-gateway': '公司网关' } }
    expect(offered({ ...own, provider: 'anthropic' }).providers).toEqual(['deepseek', 'openai', 'anthropic', 'my-gateway'])
    expect(offered({ ...own, provider: 'custom' }).providers).toEqual(['deepseek', 'openai', 'anthropic', 'custom', 'my-gateway'])
  })

  it('offers the built-in suggestions until a list is fetched, and asking the service for it', () => {
    expect(offered({ provider: 'openai', model: 'gpt-4o-mini' })).toMatchObject({ models: suggestedModels.openai, refresh: true })
    expect(offered({ provider: 'anthropic', model: 'claude-opus-5-6' })).toMatchObject({ models: suggestedModels.anthropic, refresh: true })
  })

  it('shows only the chat models the service listed, in its order, and keeps a model typed in the settings', () => {
    expect(offered({ provider: 'openai', model: 'ft:gpt-4o:org/mine' }, ['gpt-7', 'text-embedding-3-small', 'gpt-4o']).models).toEqual(['ft:gpt-4o:org/mine', 'gpt-7', 'gpt-4o'])
  })

  it('offers fetching without a key only for a service on this Mac, and never before consent', () => {
    expect(offered({ provider: 'openai', model: 'gpt-4o', hasKey: false }).refresh).toBe(false)
    expect(offered({ provider: 'custom', baseUrl: 'http://localhost:11434/v1', hasKey: false }).refresh).toBe(true)
    expect(offered({ provider: 'openai', model: 'gpt-4o', consented: false }).refresh).toBe(false)
  })
})
