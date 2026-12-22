// Inscription libre (ADR 0035, lot L3) : page fermée ou ouverte, demande d'un lien, choix du mot de passe depuis
// le lien ; écran de démarrage, de la création de l'organisation au premier appareil. Serveur simulé par
// `registerEndpoint`.
import { mockNuxtImport, mountSuspended, registerEndpoint } from '@nuxt/test-utils/runtime'
import { createError, readBody, type H3Event } from 'h3'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { useBreadcrumbs, useRuntimeConfig } from '#imports'

import LegalLinks from '~/components/LegalLinks.vue'
import StartPage from '~/pages/demarrage.vue'
import SignupPage from '~/pages/inscription.vue'

import { createFakeClient, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    navigations: [] as unknown[],
    session: null as unknown,
    open: true,
    newsletter: false,
    posts: [] as { path: string; body: Record<string, unknown> }[],
    refusal: null as null | { code: string; field?: string; status: number },
    signIns: [] as Record<string, unknown>[],
    /** La personne peut créer son organisation. */
    eligible: false,
    reloads: [] as unknown[],
    client: null as unknown,
    capabilities: ref<string[]>(['manage_enrollment']),
    meStatus: ref('success'),
    orgId: ref<string | null>('org1'),
    org: ref<{ data: unknown }>({ data: null }),
    organizations: ref<{ isPending: boolean; data: unknown }>({ isPending: false, data: [] }),
    switched: [] as string[],
    switchRefused: false,
    signedOut: 0,
  }
})

mockNuxtImport('navigateTo', () => (to: unknown) => {
  h.navigations.push(to)
  return Promise.resolve()
})
mockNuxtImport('reloadNuxtApp', () => (options: unknown) => void h.reloads.push(options))
mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c) }))
mockNuxtImport('useConsole', () => () => ({ organizations: h.organizations, activeOrganizationId: h.orgId, activeOrganization: h.org, switchOrganization: async (id: string) => { h.switched.push(id); if (h.switchRefused) return; h.orgId.value = id; h.session = { user: { id: 'u1' }, session: { activeOrganizationId: id } } }, signOut: async () => void h.signedOut++ }))
vi.mock('~/utils/altcha-solver', () => ({ solveAltcha: async () => 'solution' }))
vi.mock('~/utils/auth-client', () => ({
  authClient: {
    getSession: async () => ({ data: h.session }),
    signIn: {
      email: async (body: Record<string, unknown>) => {
        h.signIns.push(body)
        return { data: {}, error: null }
      },
    },
  },
}))

const DOCUMENTS = { cgu: 'https://pages.example.test/cgu', cgv: 'https://pages.example.test/cgv', privacy: 'https://pages.example.test/privacy', dpa: 'https://pages.example.test/dpa' }
const info = () => ({ documents: DOCUMENTS, newsletter: h.newsletter })
const accept = (path: string, answer: unknown) => ({
  method: 'POST' as const,
  handler: async (event: H3Event) => {
    h.posts.push({ path, body: (await readBody(event)) as Record<string, unknown> })
    const refusal = h.refusal
    if (refusal) throw createError({ statusCode: refusal.status, statusMessage: refusal.code, data: { code: refusal.code, field: refusal.field } })
    return answer
  },
})
registerEndpoint('/api/public/signup', () => {
  if (!h.open) throw createError({ statusCode: 404 })
  return info()
})
registerEndpoint('/api/public/signup', accept('request', { status: true }))
registerEndpoint('/api/public/signup/complete', accept('complete', { email: 'camille@example.test' }))
registerEndpoint('/api/console/signup', () => {
  if (!h.eligible) throw createError({ statusCode: 404 })
  return info()
})
registerEndpoint('/api/console/signup', accept('organization', { organizationId: 'org9' }))
registerEndpoint('/api/public/signup/challenge', () => ({ algorithm: 'SHA-256', challenge: 'c', maxnumber: 1, salt: 's', signature: 'x' }))

beforeEach(async () => {
  Object.assign(h, { session: null, open: true, newsletter: false, refusal: null, eligible: false, signedOut: 0, switchRefused: false })
  h.navigations.length = 0
  h.posts.length = 0
  h.signIns.length = 0
  h.reloads.length = 0
  h.capabilities.value = ['manage_enrollment']
  h.orgId.value = 'org1'
  h.org.value = { data: null }
  h.organizations.value = { isPending: false, data: [] }
  h.switched.length = 0
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

type Page = Awaited<ReturnType<typeof mount>>
const submit = (w: Page, id: string) => w.find(`[data-test="${id}"]`).trigger('submit')
const value = (w: Page, id: string) => (w.find(`[data-test="${id}"]`).element as HTMLInputElement).value

describe('page d’inscription', () => {
  it('fermée : retour à la connexion, aucun formulaire, avec ou sans lien', async () => {
    h.open = false
    for (const route of ['/inscription', '/inscription#jeton=abc']) {
      h.navigations.length = 0
      const w = await mount(SignupPage, { route })
      await waitFor(() => h.navigations.length > 0)
      expect(h.navigations).toEqual(['/login'])
      expect(w.find('form').exists()).toBe(false)
      await resetApp()
    }
  })

  it('session ouverte : écran de démarrage', async () => {
    h.session = { user: { id: 'u1' } }
    await mount(SignupPage, { route: '/inscription' })
    expect(h.navigations).toEqual(['/demarrage'])
  })

  it('demande d’un lien : seule l’adresse est demandée et envoyée, puis « vérifiez votre boîte »', async () => {
    const w = await mount(SignupPage, { route: '/inscription' })
    expect(w.findAll('input')).toHaveLength(1)
    await submit(w, 'signup-form')
    await waitFor(() => w.find('#signup-email-error').exists() && w.find('#signup-email-error').text() !== '')
    expect(h.posts).toEqual([])
    await w.find('[data-test="signup-email"]').setValue('camille@example.test')
    await submit(w, 'signup-form')
    await waitFor(() => w.find('[data-test="signup-resend"]').exists())
    expect(h.posts).toEqual([{ path: 'request', body: { email: 'camille@example.test', altcha: 'solution' } }])
    expect(w.text()).toContain('camille@example.test')
    // Un lien vient de partir : le renvoi attend une minute.
    expect(w.find('[data-test="signup-resend"]').attributes('disabled')).toBeDefined()
    expect(w.text()).toContain('dans une minute')
  })

  it('refus du serveur : message traduit, adresse gardée', async () => {
    h.refusal = { code: 'SIGN_UP_FULL', status: 503 }
    const w = await mount(SignupPage, { route: '/inscription' })
    await w.find('[data-test="signup-email"]').setValue('camille@example.test')
    await submit(w, 'signup-form')
    await waitFor(() => w.text().includes('momentanément complète'))
    expect(value(w, 'signup-email')).toBe('camille@example.test')
  })

  it('lien ouvert : nom et mot de passe choisis ici, compte créé, session ouverte, démarrage', async () => {
    const w = await mount(SignupPage, { route: '/inscription#jeton=abc' })
    expect(w.text()).toContain('Choisissez votre mot de passe')
    expect([value(w, 'signup-name'), value(w, 'signup-password')]).toEqual(['', ''])
    expect(h.posts).toEqual([])
    await w.find('[data-test="signup-name"]').setValue('Camille Martin')
    await w.find('[data-test="signup-password"]').setValue('Un-Mot-De-Passe-Long-42!')
    await submit(w, 'signup-complete')
    await waitFor(() => h.navigations.length > 0)
    expect(h.posts).toEqual([{ path: 'complete', body: { token: 'abc', name: 'Camille Martin', password: 'Un-Mot-De-Passe-Long-42!' } }])
    expect(h.signIns).toEqual([{ email: 'camille@example.test', password: 'Un-Mot-De-Passe-Long-42!' }])
    expect(h.navigations).toEqual(['/demarrage'])
  })

  it('lien périmé ou déjà utilisé : le dit, et propose d’en demander un autre', async () => {
    h.refusal = { code: 'SIGN_UP_LINK_INVALID', status: 400 }
    const w = await mount(SignupPage, { route: '/inscription#jeton=abc' })
    await w.find('[data-test="signup-name"]').setValue('Camille Martin')
    await w.find('[data-test="signup-password"]').setValue('Un-Mot-De-Passe-Long-42!')
    await submit(w, 'signup-complete')
    await waitFor(() => w.find('[data-test="signup-again"]').exists())
    expect(w.text()).toContain('n’est plus valable')
    await w.find('[data-test="signup-again"]').trigger('click')
    await waitFor(() => w.find('[data-test="signup-form"]').exists())
    expect(h.signIns).toEqual([])
  })
})

describe('menu latéral', () => {
  it('liens juridiques : quatre liens, la liste passe à la ligne entre deux liens', async () => {
    const legal = useRuntimeConfig().public.legal as { baseUrl: string }
    legal.baseUrl = 'https://pages.example.test'
    try {
      const w = await mountSuspended(LegalLinks, { props: { tone: 'side' } })
      expect(w.findAll('a').map((a) => a.text())).toEqual(['Mentions', 'Confidentialité', 'CGU', 'CGV'])
      expect(w.get('ul').classes()).toContain('flex-wrap')
      // Le séparateur suit son lien : aucune ligne ne commence par « · ».
      expect(w.findAll('li').map((li) => li.text().replace(/\s/g, ''))).toEqual(['Mentions·', 'Confidentialité·', 'CGU·', 'CGV'])
    } finally {
      legal.baseUrl = ''
    }
  })
})

describe('écran de démarrage', () => {
  // Page réservée aux personnes connectées : sans session, la garde de navigation mène à la connexion.
  beforeEach(() => {
    h.session = { user: { id: 'u1' }, session: {} }
  })
  const machines = (total: number) => createFakeClient({ 'GET /machines': () => ok({ items: [], total, next_offset: null }) }).client
  const selfService = { data: { id: 'org1', metadata: { rmm: { origin: 'self_service' } } } }

  it('organisation inscrite librement, sans appareil : propose d’en ajouter un', async () => {
    h.client = machines(0)
    h.org.value = selfService
    const w = await mount(StartPage, { route: '/demarrage', global: { stubs: { EnrollmentCreateModal: true } } })
    await waitFor(() => w.find('[data-test="start-add"]').exists())
    expect(h.navigations).toEqual([])
  })
  it('dès le premier appareil, ou pour une autre organisation : liste des appareils', async () => {
    h.client = machines(1)
    h.org.value = selfService
    await mount(StartPage, { route: '/demarrage' })
    await waitFor(() => h.navigations.length > 0)
    expect(h.navigations).toEqual(['/devices'])
    await resetApp()
    h.navigations.length = 0
    h.client = machines(0)
    h.org.value = { data: { id: 'org1', metadata: { rmm: { kind: 'client' } } } }
    await mount(StartPage, { route: '/demarrage' })
    await waitFor(() => h.navigations.length > 0)
    expect(h.navigations).toEqual(['/devices'])
  })
  it('membre d’une organisation, aucune active : l’active au lieu d’annoncer un problème', async () => {
    h.orgId.value = null
    h.organizations.value = { isPending: true, data: null }
    h.client = machines(0)
    const w = await mount(StartPage, { route: '/demarrage' })
    expect(w.find('[data-test="start-no-organization"]').exists()).toBe(false)
    h.organizations.value = { isPending: false, data: [{ id: 'org2' }] }
    await waitFor(() => h.switched.length > 0)
    expect(h.switched).toEqual(['org2'])
    expect(w.find('[data-test="start-no-organization"]').exists()).toBe(false)
  })
  it('activation refusée sans erreur levée : la page le dit au lieu de rester vide', async () => {
    h.orgId.value = null
    h.switchRefused = true
    h.organizations.value = { isPending: false, data: [{ id: 'org2' }] }
    h.client = machines(0)
    const w = await mount(StartPage, { route: '/demarrage' })
    await waitFor(() => w.find('[data-test="start-no-organization"]').exists())
    expect(h.switched).toEqual(['org2'])
  })
  it('compte sans organisation : la crée avec ses accords, jamais pré-cochés et exigés', async () => {
    h.orgId.value = null
    h.eligible = true
    h.newsletter = true
    h.client = machines(0)
    const w = await mount(StartPage, { route: '/demarrage' })
    await waitFor(() => w.find('[data-test="signup-organization-form"]').exists())
    expect(w.text()).not.toContain('premier appareil')
    const boxes = w.findAll('input[type="checkbox"]')
    expect(boxes).toHaveLength(3)
    for (const box of boxes) expect((box.element as HTMLInputElement).checked).toBe(false)
    expect(w.findAll('a[target="_blank"]').map((a) => a.attributes('href'))).toEqual(Object.values(DOCUMENTS))
    await w.find('[data-test="signup-organization"]').setValue('Atelier')
    await w.find('[data-test="signup-country"]').setValue('FR')
    await submit(w, 'signup-organization-form')
    await waitFor(() => w.find('#signup-terms-error').exists())
    expect(h.posts).toEqual([])
    await w.find('[data-test="signup-terms"]').setValue(true)
    await w.find('[data-test="signup-privacy"]').setValue(true)
    await submit(w, 'signup-organization-form')
    await waitFor(() => h.reloads.length > 0)
    expect(h.posts).toEqual([{ path: 'organization', body: { organizationName: 'Atelier', country: 'FR', consents: { terms: true, privacy: true, newsletter: false } } }])
    expect(h.switched).toEqual(['org9'])
  })
  it('création refusée : message traduit, saisie gardée', async () => {
    Object.assign(h, { eligible: true, refusal: { code: 'SIGN_UP_FULL', status: 503 } })
    h.orgId.value = null
    h.client = machines(0)
    const w = await mount(StartPage, { route: '/demarrage' })
    await waitFor(() => w.find('[data-test="signup-organization-form"]').exists())
    await w.find('[data-test="signup-organization"]').setValue('Atelier')
    await w.find('[data-test="signup-country"]').setValue('FR')
    await w.find('[data-test="signup-terms"]').setValue(true)
    await w.find('[data-test="signup-privacy"]').setValue(true)
    await submit(w, 'signup-organization-form')
    await waitFor(() => w.text().includes('momentanément complète'))
    expect([value(w, 'signup-organization'), h.reloads.length]).toEqual(['Atelier', 0])
  })
  it('en-tête : titre court, qui n’annonce pas un appareil sans organisation', async () => {
    h.orgId.value = null
    h.client = machines(0)
    await mount(StartPage, { route: '/demarrage' })
    expect(useBreadcrumbs().value).toEqual(['start.crumb'])
  })
  it('sans organisation active ni droit d’en créer une : le dit, propose de se reconnecter', async () => {
    h.orgId.value = null
    h.client = machines(0)
    const w = await mount(StartPage, { route: '/demarrage' })
    await waitFor(() => w.find('[data-test="start-no-organization"]').exists())
    expect(w.text()).toContain('Aucune organisation active')
    await w.find('[data-test="start-sign-in-again"]').trigger('click')
    expect(h.signedOut).toBe(1)
  })
})
