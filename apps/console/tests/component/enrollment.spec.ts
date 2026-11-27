// « Ajouter un appareil » : le secret du jeton n'est montré qu'une fois, la commande d'installation ne
// le contient jamais (il passe par l'entrée standard), et il est oublié à la fermeture.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { useNuxtApp } from '#imports'
import EnrollmentCreateModal from '~/components/EnrollmentCreateModal.vue'
import EnrollmentPage from '~/pages/devices/enrollment.vue'

import { createFakeClient, GROUP_A, GROUPS, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const SECRET = 'rmm_enr_S3cr3t-Value-0123456789abcdef'
const PIN = 'cd'.repeat(32)

function token(state = 'active') {
  return { id: '5d1c0000-0000-4000-8000-000000000001', group_id: GROUP_A, label: 'Agence Paris', created_by: 'u1', created_at: '2026-11-27T10:00:00Z', expires_at: '2026-11-28T10:00:00Z', max_uses: 5, use_count: 1, state, revoked_at: null }
}

function api(install: { agent_url: string | null; server_cert_fingerprint: string | null }) {
  return createFakeClient({
    'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
    'POST /enrollment-tokens': () => ok({ token: token(), secret: SECRET, install }, 201),
    'GET /enrollment-tokens': () => ok({ items: [token(), token('revoked')], next_offset: null }),
    'POST /enrollment-tokens/{id}/revoke': () => ok(token('revoked')),
  })
}

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'manage_enrollment']
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

async function createToken(w: Awaited<ReturnType<typeof mount>>) {
  await w.setProps({ open: true })
  await waitFor(() => !!document.body.querySelector('[data-test="token-label"]'))
  const label = document.body.querySelector<HTMLInputElement>('[data-test="token-label"]')!
  label.value = 'Agence Paris'
  label.dispatchEvent(new Event('input'))
  await waitFor(() => !!document.body.querySelector<HTMLOptionElement>(`[data-test="token-group"] option[value="${GROUP_A}"]`))
  const group = document.body.querySelector<HTMLSelectElement>('[data-test="token-group"]')!
  group.value = GROUP_A
  group.dispatchEvent(new Event('change'))
  const primary = () => document.body.querySelector<HTMLButtonElement>('form + div button:last-child')
  await waitFor(() => !!primary() && !primary()!.disabled)
  primary()!.click()
  await waitFor(() => !!document.body.querySelector('[data-test="secret"]'))
}

describe('Ajouter un appareil', () => {
  it('montre le secret une fois, avec une commande qui ne le contient pas', async () => {
    const fake = api({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN })
    h.client = fake.client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)

    const body = fake.callsTo('POST', '/enrollment-tokens')[0]?.options.body
    expect(body).toEqual({ label: 'Agence Paris', group_id: GROUP_A, valid_for_secs: 86400, max_uses: 1 })
    expect(document.body.querySelector('[data-test="secret"]')?.textContent).toBe(SECRET)
    expect(document.body.querySelector('[data-test="secret-once"]')?.textContent).toContain('ne sera plus jamais affiché')
    const command = document.body.querySelector('[data-test="install-command"]')?.textContent ?? ''
    expect(command).toContain("--server-url 'wss://agents.exemple.fr/agent'")
    expect(command).toContain(`--pin '${PIN}'`)
    expect(command).toMatch(/\| \.\\rmm-agent\.exe install .* --enrollment-token-file -$/)
    expect(command).not.toContain(SECRET)

    // Fermeture : le secret disparaît du DOM et de l'état ; une réouverture repart d'un formulaire vierge.
    await w.setProps({ open: false })
    await waitFor(() => !document.body.innerHTML.includes(SECRET))
    await w.setProps({ open: true })
    await waitFor(() => !!document.body.querySelector('[data-test="token-label"]'))
    expect(document.body.innerHTML).not.toContain(SECRET)
    expect(JSON.stringify(useNuxtApp().payload.state)).not.toContain(SECRET)
  })

  it('sans URL du plan agent : avertissement au lieu d’une commande trompeuse', async () => {
    h.client = api({ agent_url: null, server_cert_fingerprint: null }).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    expect(document.body.querySelector('[data-test="install-command"]')).toBeNull()
    expect(document.body.querySelector('[data-test="install-missing"]')?.textContent).toContain('RMM_AGENT_PUBLIC_URL')
  })
})

describe('Jetons d’enrôlement', () => {
  it('liste les jetons ; seul un jeton actif est révocable', async () => {
    const fake = api({ agent_url: null, server_cert_fingerprint: null })
    h.client = fake.client
    const w = await mount(EnrollmentPage, { route: '/devices/enrollment' })
    await waitFor(() => w.findAll('[data-test="token-row"]').length === 2)
    expect(w.findAll('[data-test="revoke"]')).toHaveLength(1)
    expect(w.text()).toContain('1/5')
    expect(w.text()).toContain('Révoqué')
    expect(w.text()).not.toContain(SECRET)
  })

  it('sans la capacité manage_enrollment : écran refusé, aucune action', async () => {
    h.capabilities.value = ['view_machines']
    h.client = api({ agent_url: null, server_cert_fingerprint: null }).client
    const w = await mount(EnrollmentPage, { route: '/devices/enrollment' })
    expect(w.text()).toContain('Votre rôle ne donne pas accès à cet écran.')
    expect(w.find('[data-test="add-device"]').exists()).toBe(false)
  })
})
