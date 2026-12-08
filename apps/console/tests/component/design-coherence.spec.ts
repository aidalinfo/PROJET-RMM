// Recette design du 8 décembre 2026 (#125), moitié « cohérence, erreurs, connexion » : page d'erreur RMM,
// états d'erreur distincts des états vides, connexion validée dans la charte, aide (étape 2 annoncée une
// fois), Paramètres au téléphone (liste des sections, puis une page par section).
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h as hyper } from 'vue'

import ErrorPage from '~/error.vue'
import ErrorState from '~/components/ErrorState.vue'
import SettingsShell from '~/components/SettingsShell.vue'
import HelpPage from '~/pages/help/index.vue'
import LoginPage from '~/pages/login/index.vue'
import ScriptsPage from '~/pages/scripts/index.vue'
import SettingsIndex from '~/pages/settings/index.vue'

import { createFakeClient, mount, ok, resetApp, settle, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    navigations: [] as unknown[][],
    signIns: [] as unknown[],
    session: null as unknown,
    billing: ref('unavailable'),
    client: null as unknown,
  }
})

mockNuxtImport('navigateTo', () => (...args: unknown[]) => {
  h.navigations.push(args)
  return Promise.resolve()
})
mockNuxtImport('useBilling', () => () => ({ state: h.billing }))
vi.mock('~/utils/auth-client', () => ({
  authClient: {
    getSession: async () => ({ data: h.session }),
    signIn: { email: async (body: unknown) => {
      h.signIns.push(body)
      return { data: null, error: { code: 'INVALID_EMAIL_OR_PASSWORD', status: 401 } }
    } },
    useSession: () => ({ value: { data: null } }),
  },
  isOAuthSignatureError: () => false,
  oauthRedirectUrl: () => null,
  oauthRequestExpired: () => false,
  oauthSearch: () => '',
}))

vi.mock('~/utils/rmm-client', async (original) => ({
  ...(await original<typeof import('~/utils/rmm-client')>()),
  useRmmClient: () => h.client,
}))

// Gabarit doublé : le test lit lequel la page d'erreur choisit, sans monter la coque et ses appels.
const LayoutStub = defineComponent({
  name: 'NuxtLayout',
  props: { name: { type: String, default: 'default' } },
  setup(props, { slots }) {
    return () => hyper('div', { 'data-layout': props.name }, slots.default?.())
  },
})
const withLayoutStub = { stubs: { NuxtLayout: LayoutStub } }

function setWidth(width: number) {
  ;(window as unknown as { happyDOM: { setViewport(v: { width: number; height: number }): void } }).happyDOM.setViewport({ width, height: 800 })
}

beforeEach(async () => {
  h.navigations.length = 0
  h.signIns.length = 0
  h.session = null
  await resetApp()
})
afterEach(async () => {
  await resetApp()
  setWidth(1024)
})

describe('état d’erreur (point 10)', () => {
  it('icône d’alerte, titre, détail, puis « Réessayer » en dessous', async () => {
    const w = await mount(ErrorState, { props: { title: 'Impossible de charger les paquets.', detail: 'Erreur interne du serveur.' } })
    expect(w.attributes('role')).toBe('alert')
    expect(w.find('[data-test="error-icon"]').exists()).toBe(true)
    expect(w.get('[data-test="error-title"]').text()).toBe('Impossible de charger les paquets.')
    expect(w.get('[data-test="error-detail"]').text()).toBe('Erreur interne du serveur.')
    // Le bouton est le dernier enfant (sous le texte), pas dans la phrase.
    expect(w.element.lastElementChild?.getAttribute('data-test')).toBe('error-retry')
    await w.get('[data-test="error-retry"]').trigger('click')
    expect(w.emitted('retry')).toHaveLength(1)
  })

  it('pas de « Réessayez. » suivi du bouton « Réessayer » : le détail générique est masqué', async () => {
    const w = await mount(ErrorState, { props: { title: 'Impossible de charger les paquets.', detail: 'Une erreur est survenue. Réessayez.' } })
    expect(w.find('[data-test="error-detail"]').exists()).toBe(false)
    expect(w.text()).not.toContain('Réessayez.')
    expect(w.text()).toContain('Réessayer')
  })
})

describe('page d’erreur (point 2)', () => {
  it('404 sans session : en français, dans la charte, avec un retour à l’accueil', async () => {
    setWidth(375)
    const w = await mount(ErrorPage, { props: { error: { statusCode: 404, message: 'Page not found: /page-inexistante' } }, route: '/page-inexistante', global: withLayoutStub })
    await waitFor(() => w.find('[data-test="error-page"]').exists())
    expect(w.get('[data-test="error-title"]').text()).toBe('Page introuvable')
    expect(w.get('[data-test="error-status"]').text()).toBe('Erreur 404')
    expect(w.get('[data-test="error-text"]').text()).toContain('ne correspond à aucune page de la console')
    expect(w.text()).not.toContain('Page not found')
    expect(w.text()).not.toContain('Go back home')
    expect(w.get('[data-test="error-home"]').text()).toBe('Retour à l’accueil')
  })

  it('404 avec session : dans la coque de la console (menu) ; sans session, gabarit de connexion', async () => {
    h.session = { user: { id: 'u1' }, session: {} }
    const inShell = await mount(ErrorPage, { props: { error: { statusCode: 404, message: 'x' } }, route: '/page-inexistante', global: withLayoutStub })
    await waitFor(() => inShell.find('[data-test="error-page"]').exists())
    expect(inShell.get('[data-layout]').attributes('data-layout')).toBe('default')
    h.session = null
    const alone = await mount(ErrorPage, { props: { error: { statusCode: 404, message: 'x' } }, route: '/page-inexistante', global: withLayoutStub })
    await waitFor(() => alone.find('[data-test="error-page"]').exists())
    expect(alone.get('[data-layout]').attributes('data-layout')).toBe('auth')
  })

  it('erreur autre que 403 ou 404 : gabarit de connexion même avec session (la coque peut être en cause)', async () => {
    h.session = { user: { id: 'u1' }, session: {} }
    const w = await mount(ErrorPage, { props: { error: { statusCode: 500, message: 'x' } }, route: '/devices', global: withLayoutStub })
    await waitFor(() => w.find('[data-test="error-page"]').exists())
    expect(w.get('[data-layout]').attributes('data-layout')).toBe('auth')
  })

  it('autre erreur : titre générique et « Réessayer »', async () => {
    setWidth(375)
    const w = await mount(ErrorPage, { props: { error: { statusCode: 500, message: 'boom' } }, route: '/devices', global: withLayoutStub })
    await waitFor(() => w.find('[data-test="error-page"]').exists())
    expect(w.get('[data-test="error-title"]').text()).toBe('Une erreur est survenue')
    expect(w.get('[data-test="error-reload"]').text()).toBe('Réessayer')
  })
})

describe('connexion (point 13)', () => {
  it('pas de validation du navigateur, pas de texte indicatif dans le mot de passe', async () => {
    const w = await mount(LoginPage, { route: '/login' })
    expect(w.get('[data-test="login-form"]').attributes('novalidate')).toBeDefined()
    expect(w.get('[data-test="login-password"]').attributes('placeholder')).toBeUndefined()
  })

  it('champs vides : erreurs de champ dans la charte, sous chaque champ, rien n’est envoyé', async () => {
    const w = await mount(LoginPage, { route: '/login' })
    await w.get('[data-test="login-form"]').trigger('submit')
    await settle()
    expect(w.get('[data-test="login-email-error"]').text()).toBe('Saisissez votre adresse e-mail.')
    expect(w.get('[data-test="login-password-error"]').text()).toBe('Saisissez votre mot de passe.')
    expect(w.get('[data-test="login-email"]').attributes('aria-invalid')).toBe('true')
    expect(w.get('[data-test="login-email"]').attributes('aria-describedby')).toBe('login-email-error')
    expect(h.signIns).toEqual([])
  })

  it('adresse incomplète signalée, puis l’erreur disparaît à la correction ; un envoi valide part', async () => {
    const w = await mount(LoginPage, { route: '/login' })
    await w.get('[data-test="login-email"]').setValue('prenom.nom')
    await w.get('[data-test="login-password"]').setValue('secret-de-test')
    await w.get('[data-test="login-form"]').trigger('submit')
    await settle()
    expect(w.get('[data-test="login-email-error"]').text()).toContain('Adresse e-mail incomplète')
    expect(w.find('[data-test="login-password-error"]').exists()).toBe(false)
    await w.get('[data-test="login-email"]').setValue('prenom.nom@entreprise.fr')
    await settle()
    expect(w.find('[data-test="login-email-error"]').exists()).toBe(false)
    await w.get('[data-test="login-form"]').trigger('submit')
    await settle()
    expect(h.signIns).toEqual([{ email: 'prenom.nom@entreprise.fr', password: 'secret-de-test' }])
  })
})

describe('aide (point 14)', () => {
  it('« Étape 2 · selon le système » une seule fois, au lieu d’un « Étape 2 » par carte', async () => {
    const w = await mount(HelpPage, { route: '/help' })
    expect(w.findAll('[data-test="help-step-2"]')).toHaveLength(1)
    expect(w.get('[data-test="help-step-2"]').text()).toBe('Étape 2 · selon le système')
    expect(w.text().match(/Étape 2/g)).toHaveLength(1)
    expect(w.text()).toContain('Étape 1')
  })
})

describe('Paramètres au téléphone (point 17)', () => {
  beforeEach(() => {
    h.session = { user: { id: 'u1' }, session: {} }
  })

  it('375 px : /settings liste les sections, sans renvoi', async () => {
    setWidth(375)
    const w = await mount(SettingsIndex, { route: '/settings' })
    await settle()
    expect(h.navigations).toEqual([])
    const nav = w.get('[data-test="settings-nav"]')
    expect(nav.classes()).toContain('w-full')
    expect(w.get('[data-test="settings-section-profile"]').attributes('href')).toBe('/settings/profile')
    expect(w.get('[data-test="settings-section-policies"]').attributes('href')).toBe('/settings/policies')
    expect(w.find('[data-test="settings-back"]').exists()).toBe(false)
  })

  it('1 280 px : /settings mène au profil, menu à gauche', async () => {
    setWidth(1280)
    await mount(SettingsIndex, { route: '/settings' })
    await settle()
    expect(h.navigations[0]).toEqual(['/settings/profile', { replace: true }])
  })

  it('page d’une section : retour vers la liste au téléphone, menu masqué sous 960 px', async () => {
    const w = await mount(SettingsShell, { route: '/settings/profile' })
    await settle()
    expect(w.get('[data-test="settings-back"]').attributes('href')).toBe('/settings')
    expect(w.get('[data-test="settings-back"]').classes()).toContain('min-[960px]:hidden')
    expect(w.get('[data-test="settings-nav"]').classes()).toContain('max-[959.98px]:hidden')
  })
})

describe('Bibliothèque : bouton principal dans l’en-tête (point 12)', () => {
  it('« Nouveau script » est rendu dans l’en-tête de la page et ouvre le formulaire', async () => {
    h.session = { user: { id: 'u1' }, session: {} }
    h.client = createFakeClient({
      'GET /me': () => ok({ user_id: 'u1', organization_id: 'o1', role: 'owner', capabilities: ['manage_scripts', 'run_commands'] }),
      'GET /scripts': () => ok({ items: [], next_offset: null }),
    }).client
    const w = await mount(ScriptsPage, { route: '/scripts' })
    await waitFor(() => w.find('[data-test="page-head"] [data-test="new-script"]').exists())
    expect(w.findAll('[data-test="new-script"]')).toHaveLength(1)
    await w.get('[data-test="page-head"] [data-test="new-script"]').trigger('click')
    await waitFor(() => document.querySelector('[data-test="script-name"]') !== null)
  })
})
