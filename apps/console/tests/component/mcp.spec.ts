// Serveur MCP, écrans de la console (spec 2026-11-30-mcp-design §4.1) : écran de consentement (demande
// signée décrite par le serveur, organisations lisibles, décision envoyée au fournisseur puis suivie) et
// écran « Agents IA » (adresse du serveur, commande Claude Code, connexions et révocation), en FR et EN.
import { mockNuxtImport, registerEndpoint } from '@nuxt/test-utils/runtime'
import { createError, readBody } from 'h3'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { useNuxtApp } from '#imports'
import ConsentPage from '~/pages/consent.vue'
import AiAgentsPage from '~/pages/settings/ai-agents.vue'

import en from '../../i18n/locales/en.json'
import { mount, resetApp, settle, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    user: ref<{ email: string } | null>({ email: 'claire@exemple.fr' }),
    navigations: [] as { to: unknown; options: unknown }[],
    decisions: [] as unknown[],
    deletions: [] as string[],
    consentInfo: null as unknown,
    consentIpDenied: false,
    connections: [] as unknown[],
  }
})

mockNuxtImport('useConsole', () => () => ({ user: h.user, activeOrganizationId: { value: null }, allowed: () => true }))
mockNuxtImport('navigateTo', () => (to: unknown, options?: unknown) => {
  h.navigations.push({ to, options })
  return Promise.resolve()
})
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

registerEndpoint('/api/console/mcp-consent', () => {
  if (h.consentIpDenied) throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IP_NOT_ALLOWED' } })
  if (!h.consentInfo) throw new Error('introuvable')
  return h.consentInfo
})
registerEndpoint('/api/auth/oauth2/consent', {
  method: 'POST',
  handler: async (event) => {
    const body = (await readBody(event)) as { accept: boolean }
    h.decisions.push(body)
    return { redirect: true, url: body.accept ? 'http://127.0.0.1:53682/callback?code=abc&state=s' : 'http://127.0.0.1:53682/callback?error=access_denied&state=s' }
  },
})
registerEndpoint('/.well-known/oauth-protected-resource', () => ({ resource: 'https://console.exemple.fr/mcp', authorization_servers: ['https://console.exemple.fr'], bearer_methods_supported: ['header'] }))
registerEndpoint('/api/console/mcp-clients', () => h.connections)
registerEndpoint('/api/console/mcp-clients/cli-1', {
  method: 'DELETE',
  handler: () => {
    h.deletions.push('cli-1')
    h.connections = []
    return { ok: true }
  },
})

const SIGNED = 'response_type=code&client_id=cli-1&redirect_uri=http%3A%2F%2F127.0.0.1%3A53682%2Fcallback&exp=9999999999&sig=c2lnbmF0dXJl'

function at(url: string) {
  window.history.replaceState({}, '', url)
}

beforeEach(async () => {
  await resetApp()
  h.navigations.length = 0
  h.decisions.length = 0
  h.deletions.length = 0
  h.user.value = { email: 'claire@exemple.fr' }
  h.consentInfo = { clientName: 'Claude Code', redirectHost: '127.0.0.1:53682', organizations: [{ id: 'org-1', name: 'Cabinet Morel', role: 'owner' }] }
  h.connections = [{ clientId: 'cli-1', name: 'Claude Code', host: '127.0.0.1:53682', createdAt: '2026-11-30T09:00:00Z' }]
})
afterEach(async () => {
  at('/')
  await resetApp()
})

describe('écran de consentement', () => {
  it('décrit le client, l’hôte de retour et les organisations lisibles', async () => {
    at(`/consent?${SIGNED}`)
    const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => w.find('[data-test="consent"]').exists())
    expect(w.text()).toContain('Claude Code demande l’accès à votre compte')
    expect(w.get('[data-test="consent-host"]').text()).toContain('127.0.0.1:53682')
    expect(w.get('[data-test="consent-orgs"]').text()).toContain('Cabinet Morel')
    expect(w.get('[data-test="consent-orgs"]').text()).toContain('Propriétaire')
    expect(w.text()).toContain('lecture seule')
    expect(w.text()).toContain('claire@exemple.fr')
  })

  it('sans la portée rmm:actions : aucune ligne « Proposer des actions », lecture seule annoncée', async () => {
    h.consentInfo = { clientName: 'Claude Code', redirectHost: '127.0.0.1:53682', organizations: [], scopes: ['openid', 'offline_access'] }
    at(`/consent?${SIGNED}`)
    const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => w.find('[data-test="consent"]').exists())
    expect(w.find('[data-test="consent-ability-actions"]').exists()).toBe(false)
    expect(w.get('[data-test="consent-ability-readOnly"]').text()).toContain('lecture seule')
  })

  it('portée rmm:actions demandée : la ligne des actions validées par la personne, plus « lecture seule »', async () => {
    h.consentInfo = { clientName: 'Claude Code', redirectHost: '127.0.0.1:53682', organizations: [], scopes: ['openid', 'offline_access', 'rmm:actions'] }
    at(`/consent?${SIGNED}`)
    const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => w.find('[data-test="consent"]').exists())
    expect(w.get('[data-test="consent-ability-actions"]').text()).toBe('Proposer des actions sur les appareils, dont des sessions où l’agent IA voit l’écran et utilise la souris et le clavier (chaque action et chaque session sera validée par vous dans la console).')
    expect(w.get('[data-test="consent-ability-noDirectAction"]').text()).toContain('attend votre validation')
    expect(w.find('[data-test="consent-ability-readOnly"]').exists()).toBe(false)
    expect(w.text()).not.toContain('lecture seule')
  })

  it('portée rmm:actions demandée, en anglais', async () => {
    const i18n = useNuxtApp().$i18n as unknown as { setLocaleMessage: (code: string, messages: unknown) => void; locale: { value: string } }
    i18n.setLocaleMessage('en', en)
    i18n.locale.value = 'en'
    h.consentInfo = { clientName: 'Claude Code', redirectHost: '127.0.0.1:53682', organizations: [], scopes: ['rmm:actions'] }
    at(`/consent?${SIGNED}`)
    const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => w.find('[data-test="consent"]').exists())
    expect(w.get('[data-test="consent-ability-actions"]').text()).toBe('Propose actions on devices, including sessions where the AI agent sees the screen and uses the mouse and keyboard (you will approve each action and each session in the console).')
  })

  it('« Autoriser » envoie la demande signée au fournisseur et suit l’URL rendue', async () => {
    at(`/consent?${SIGNED}`)
    const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => w.find('[data-test="consent-approve"]').exists())
    await w.get('[data-test="consent-approve"]').trigger('click')
    await waitFor(() => h.navigations.some((n) => String(n.to).startsWith('http://127.0.0.1')))
    expect(h.decisions).toEqual([{ accept: true, oauth_query: SIGNED }])
    expect(h.navigations.at(-1)).toEqual({ to: 'http://127.0.0.1:53682/callback?code=abc&state=s', options: { external: true, replace: true } })
  })

  it('« Refuser » envoie accept: false', async () => {
    at(`/consent?${SIGNED}`)
    const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => w.find('[data-test="consent-deny"]').exists())
    await w.get('[data-test="consent-deny"]').trigger('click')
    await waitFor(() => h.decisions.length > 0)
    expect(h.decisions).toEqual([{ accept: false, oauth_query: SIGNED }])
  })

  it('aucune organisation à accès IA activé : avertissement explicite', async () => {
    h.consentInfo = { clientName: 'Claude Code', redirectHost: '127.0.0.1:53682', organizations: [] }
    at(`/consent?${SIGNED}`)
    const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => w.find('[data-test="consent-no-orgs"]').exists())
    expect(w.get('[data-test="consent-no-orgs"]').text()).toContain('Aucune de vos organisations')
  })

  it('demande non signée, ou refusée par le serveur : écran d’erreur, aucun bouton', async () => {
    at('/consent?client_id=cli-1')
    const unsigned = await mount(ConsentPage, { route: '/consent?client_id=cli-1' })
    await settle()
    expect(unsigned.find('[data-test="consent-invalid"]').exists()).toBe(true)
    expect(unsigned.find('[data-test="consent-approve"]').exists()).toBe(false)

    h.consentInfo = null
    at(`/consent?${SIGNED}`)
    const refused = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => refused.find('[data-test="consent-invalid"]').exists())
    expect(refused.find('[data-test="consent-approve"]').exists()).toBe(false)
  })

  it('adresse refusée par la liste d’IP d’une organisation lisible (#150) : message dédié, aucun bouton', async () => {
    h.consentInfo = { clientName: 'Claude Code', redirectHost: '127.0.0.1:53682', organizations: [] }
    h.consentIpDenied = true
    try {
      at(`/consent?${SIGNED}`)
      const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
      await waitFor(() => w.find('[data-test="consent-ip-denied"]').exists())
      expect(w.get('[data-test="consent-ip-denied"]').text()).toContain('liste d’IP')
      expect(w.find('[data-test="consent-approve"]').exists()).toBe(false)
    } finally {
      h.consentIpDenied = false
    }
  })

  it('en anglais', async () => {
    const i18n = useNuxtApp().$i18n as unknown as { setLocaleMessage: (code: string, messages: unknown) => void; locale: { value: string } }
    i18n.setLocaleMessage('en', en)
    i18n.locale.value = 'en'
    at(`/consent?${SIGNED}`)
    const w = await mount(ConsentPage, { route: `/consent?${SIGNED}` })
    await waitFor(() => w.find('[data-test="consent"]').exists())
    expect(w.text()).toContain('Claude Code is requesting access to your account')
    expect(w.get('[data-test="consent-approve"]').text()).toBe('Authorize')
    expect(w.get('[data-test="consent-orgs"]').text()).toContain('Owner')
  })
})

describe('écran « Agents IA »', () => {
  it('adresse du serveur MCP (ressource annoncée), commande Claude Code, mode d’emploi et limites d’accès', async () => {
    const w = await mount(AiAgentsPage, { route: '/settings/ai-agents' })
    await waitFor(() => w.get('[data-test="mcp-url"]').text() === 'https://console.exemple.fr/mcp')
    expect(w.get('[data-test="mcp-command"]').text()).toBe('claude mcp add --transport http rmm https://console.exemple.fr/mcp')
    expect(w.get('[data-test="mcp-claude-ai"]').text()).toContain('Connecteurs')
    expect(w.get('[data-test="mcp-access-note"]').text()).toContain('La liste d’IP de l’organisation ne s’applique pas aux agents IA')
  })

  it('mes connexions : liste puis révocation', async () => {
    const w = await mount(AiAgentsPage, { route: '/settings/ai-agents' })
    await waitFor(() => w.find('[data-test="mcp-revoke-cli-1"]').exists())
    expect(w.get('[data-test="mcp-connection-cli-1"]').text()).toContain('Claude Code')
    expect(w.get('[data-test="mcp-connection-cli-1"]').text()).toContain('127.0.0.1:53682')
    await w.get('[data-test="mcp-revoke-cli-1"]').trigger('click')
    await waitFor(() => w.find('[data-test="mcp-no-connections"]').exists())
    expect(h.deletions).toEqual(['cli-1'])
  })

  it('en anglais', async () => {
    const i18n = useNuxtApp().$i18n as unknown as { setLocaleMessage: (code: string, messages: unknown) => void; locale: { value: string } }
    i18n.setLocaleMessage('en', en)
    i18n.locale.value = 'en'
    h.connections = []
    const w = await mount(AiAgentsPage, { route: '/settings/ai-agents' })
    await waitFor(() => w.find('[data-test="mcp-no-connections"]').exists())
    expect(w.text()).toContain('MCP server')
    expect(w.get('[data-test="mcp-no-connections"]').text()).toBe('No authorized application.')
    expect(w.get('[data-test="mcp-access-note"]').text()).toContain('does not apply to AI agents')
  })
})
