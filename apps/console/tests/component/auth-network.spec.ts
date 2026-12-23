// Réseau coupé ou serveur injoignable sur les écrans de compte (rl-0a50f703) : l'appel ne rend pas d'erreur, il
// REJETTE (`TypeError` de `fetch`, relancé par le client Better Auth). Chaque écran le dit alors dans un
// `role="alert"`, réactive son bouton, garde la saisie et ne change pas de page. Le message est le même
// quelle que soit l'adresse : il ne dit rien de l'existence d'un compte.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import AccountSetupPage from '~/pages/account-setup.vue'
import ForgotPage from '~/pages/forgot-password/index.vue'
import LoginPage from '~/pages/login/index.vue'
import TwoFactorPage from '~/pages/login/two-factor.vue'
import ResetPage from '~/pages/reset-password.vue'
import SecurityPage from '~/pages/settings/security.vue'

import { mount, resetApp, settle, waitFor } from './helpers'

const NETWORK = 'Impossible de joindre le serveur. Vérifiez votre connexion réseau, puis réessayez.'
const GENERIC = 'Une erreur est survenue. Réessayez.'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    navigations: [] as unknown[],
    toasts: [] as { title?: string }[],
    calls: [] as string[],
    /** Appels qui échouent : tous, ou seulement ceux nommés. */
    down: 'all' as 'all' | string[],
    failure: (() => new TypeError('Failed to fetch')) as () => unknown,
    session: ref<{ data: { user: Record<string, unknown> } }>({ data: { user: {} } }),
    account: {} as Record<string, unknown>,
  }
})

mockNuxtImport('navigateTo', () => (to: unknown) => {
  h.navigations.push(to)
  return Promise.resolve()
})
mockNuxtImport('useToast', () => () => ({ add: (toast: { title?: string }) => h.toasts.push(toast) }))
mockNuxtImport('useBilling', () => () => ({ state: { value: 'unavailable' } }))
mockNuxtImport('useConsole', () => () => ({ session: h.session, allowed: () => true }))
vi.mock('~/utils/auth-client', () => {
  const call = (name: string, data: () => unknown = () => ({})) => async () => {
    h.calls.push(name)
    if (h.down === 'all' || h.down.includes(name)) throw h.failure()
    return { data: data(), error: null }
  }
  return {
    authClient: {
      useSession: () => h.session,
      getSession: call('getSession', () => ({ user: h.account, session: {} })),
      signOut: call('signOut'),
      signIn: { email: call('signIn') },
      requestPasswordReset: call('requestPasswordReset'),
      resetPassword: call('resetPassword'),
      changePassword: call('changePassword'),
      twoFactor: {
        enable: call('enable', () => ({ totpURI: 'otpauth://totp/x?secret=ABCDEFGH', backupCodes: ['code-1', 'code-2'] })),
        disable: call('disable'),
        generateBackupCodes: call('generateBackupCodes', () => ({ backupCodes: ['code-3'] })),
        verifyTotp: call('verifyTotp'),
        verifyBackupCode: call('verifyBackupCode'),
      },
    },
    isOAuthSignatureError: () => false,
    oauthRedirectUrl: () => null,
    oauthRequestExpired: () => false,
    oauthSearch: () => '',
  }
})

beforeEach(async () => {
  await resetApp()
  Object.assign(h, { navigations: [], toasts: [], calls: [], down: 'all', failure: () => new TypeError('Failed to fetch'), account: {} })
  h.session.value = { data: { user: {} } }
})
afterEach(resetApp)

type Wrapper = Awaited<ReturnType<typeof mount>>

/** Page chargée avec le réseau (la garde de navigation lit la session), puis la coupure prévue par le test. */
async function mountThenCut(...args: Parameters<typeof mount>): Promise<Wrapper> {
  const down = h.down
  h.down = []
  const w = await mount(...args)
  await settle()
  Object.assign(h, { down, navigations: [], calls: [], toasts: [] })
  return w
}
const alerts = (w: Wrapper) => w.findAll('[role="alert"]').map((a) => a.text())
const submitButton = (w: Wrapper, form: string) => w.get(`${form} button[type="submit"]`)

describe('connexion, réseau coupé', () => {
  async function signIn(email: string) {
    const w = await mountThenCut(LoginPage, { route: '/login' })
    await w.get('[data-test="login-email"]').setValue(email)
    await w.get('[data-test="login-password"]').setValue('secret-de-test')
    await w.get('[data-test="login-form"]').trigger('submit')
    await settle()
    return w
  }

  it('le dit dans une alerte, rend le bouton, garde la saisie et reste sur la page', async () => {
    const w = await signIn('prenom.nom@exemple.fr')
    expect(h.calls).toEqual(['signIn'])
    expect(alerts(w)).toEqual([NETWORK])
    expect(submitButton(w, '[data-test="login-form"]').attributes('disabled')).toBeUndefined()
    expect((w.get('[data-test="login-email"]').element as HTMLInputElement).value).toBe('prenom.nom@exemple.fr')
    expect((w.get('[data-test="login-password"]').element as HTMLInputElement).value).toBe('secret-de-test')
    expect(h.navigations).toEqual([])
  })

  it('même message pour toute adresse, sans un mot sur le compte', async () => {
    const first = alerts(await signIn('compte.connu@exemple.fr'))
    const second = alerts(await signIn('personne@exemple.fr'))
    expect(first).toEqual([NETWORK])
    expect(second).toEqual(first)
    expect(NETWORK).not.toMatch(/compte|adresse|e-mail|mot de passe|existe/i)
  })

  it('nouvel essai : l’alerte est retirée puis remise (relue par le lecteur d’écran), et disparaît au retour du réseau', async () => {
    const w = await signIn('prenom.nom@exemple.fr')
    const before = w.get('[role="alert"]').element
    await w.get('[data-test="login-form"]').trigger('submit')
    await settle()
    expect(alerts(w)).toEqual([NETWORK])
    expect(w.get('[role="alert"]').element).not.toBe(before)
    h.down = []
    await w.get('[data-test="login-form"]').trigger('submit')
    await settle()
    expect(alerts(w)).toEqual([])
    expect(h.navigations).toEqual(['/'])
  })

  it('autre exception : message générique, jamais « réseau »', async () => {
    h.failure = () => new Error('panne inattendue')
    expect(alerts(await signIn('prenom.nom@exemple.fr'))).toEqual([GENERIC])
  })
})

describe('second facteur, réseau coupé', () => {
  it('code de l’application, puis code de secours', async () => {
    const w = await mountThenCut(TwoFactorPage, { route: '/login/two-factor' })
    await w.get('[data-test="two-factor-code"]').setValue('123456')
    await w.get('[data-test="two-factor-form"]').trigger('submit')
    await settle()
    expect(alerts(w)).toEqual([NETWORK])
    expect(submitButton(w, '[data-test="two-factor-form"]').attributes('disabled')).toBeUndefined()

    // Le changement de mode est un lien ou un bouton selon les versions : trouvé par son texte.
    await w.findAll('[data-test="two-factor-form"] a, [data-test="two-factor-form"] button[type="button"]').at(-1)!.trigger('click')
    await settle()
    expect(alerts(w)).toEqual([])
    await w.get('[data-test="two-factor-code"]').setValue('abcd-efgh')
    await w.get('[data-test="two-factor-form"]').trigger('submit')
    await settle()
    expect(h.calls).toEqual(['verifyTotp', 'verifyBackupCode'])
    expect(alerts(w)).toEqual([NETWORK])
    expect(h.navigations).toEqual([])
  })
})

describe('mot de passe oublié, réseau coupé', () => {
  it('ne prétend pas que le message est parti', async () => {
    const w = await mountThenCut(ForgotPage, { route: '/forgot-password' })
    await w.get('[data-test="forgot-email"]').setValue('prenom.nom@exemple.fr')
    await w.get('[data-test="forgot-form"]').trigger('submit')
    await settle()
    expect(h.calls).toEqual(['requestPasswordReset'])
    expect(alerts(w)).toEqual([NETWORK])
    expect(submitButton(w, '[data-test="forgot-form"]').attributes('disabled')).toBeUndefined()
    expect(h.navigations).toEqual([])
  })
})

describe('nouveau mot de passe, réseau coupé', () => {
  it('garde le formulaire et la saisie', async () => {
    const w = await mountThenCut(ResetPage, { route: '/reset-password?token=jeton-de-test' })
    await w.get('[data-test="reset-password"]').setValue('douze-caracteres')
    await w.get('[data-test="reset-confirm"]').setValue('douze-caracteres')
    await w.get('[data-test="reset-form"]').trigger('submit')
    await settle()
    expect(h.calls).toEqual(['resetPassword'])
    expect(alerts(w)).toEqual([NETWORK])
    expect(submitButton(w, '[data-test="reset-form"]').attributes('disabled')).toBeUndefined()
    expect((w.get('[data-test="reset-password"]').element as HTMLInputElement).value).toBe('douze-caracteres')
  })
})

describe('sécuriser mon compte, réseau coupé', () => {
  function requires(user: Record<string, unknown>) {
    h.account = user
    h.session.value = { data: { user: { ...user } } }
  }
  async function changePassword(w: Wrapper) {
    await w.get('[data-test="setup-current-password"]').setValue('Ancien-mot2passe!')
    await w.get('[data-test="setup-new-password"]').setValue('Nouveau-mot2passe!')
    await w.get('[data-test="setup-confirm-password"]').setValue('Nouveau-mot2passe!')
    await w.get('[data-test="setup-password"] form').trigger('submit')
    await settle()
  }

  it('changement de mot de passe : le dit et garde la saisie', async () => {
    requires({ id: 'u1', passwordChangeRequired: true })
    const w = await mountThenCut(AccountSetupPage)
    await changePassword(w)
    expect(alerts(w)).toEqual([NETWORK])
    expect(w.get('[data-test="setup-password-submit"]').attributes('disabled')).toBeUndefined()
    expect(h.toasts).toEqual([])
  })

  it('mot de passe changé, puis coupure à la relecture du compte : le dit et permet de réessayer', async () => {
    requires({ id: 'u1', passwordChangeRequired: true })
    h.down = ['getSession']
    const w = await mountThenCut(AccountSetupPage)
    await changePassword(w)
    expect(h.toasts.map((toast) => toast.title)).toEqual(['Mot de passe changé'])
    expect(alerts(w)).toHaveLength(1)
    expect(w.get('[role="alert"] [data-test="error-title"]').text()).toBe(NETWORK)
    expect(h.navigations).toEqual([])
    h.down = []
    h.account = { id: 'u1', passwordChangeRequired: false }
    await w.get('[data-test="error-retry"]').trigger('click')
    await waitFor(() => h.navigations.includes('/'))
    expect(alerts(w)).toEqual([])
  })

  it('double authentification : mot de passe, code, puis « Accéder à la console »', async () => {
    requires({ id: 'u1', twoFactorRequired: true, twoFactorEnabled: false })
    const w = await mountThenCut(AccountSetupPage)
    await w.get('[data-test="setup-two-factor-password"]').setValue('Nouveau-mot2passe!')
    await w.get('[data-test="setup-two-factor"] form').trigger('submit')
    await settle()
    expect(alerts(w)).toEqual([NETWORK])
    expect(w.get('[data-test="setup-two-factor-start"]').attributes('disabled')).toBeUndefined()

    h.down = ['verifyTotp']
    await w.get('[data-test="setup-two-factor"] form').trigger('submit')
    await waitFor(() => w.find('[data-test="setup-two-factor-code"]').exists())
    expect(alerts(w)).toEqual([])
    await w.get('[data-test="setup-two-factor-code"]').setValue('123456')
    await w.get('[data-test="setup-two-factor"] form').trigger('submit')
    await settle()
    expect(alerts(w)).toEqual([NETWORK])

    h.down = ['getSession']
    await w.get('[data-test="setup-two-factor"] form').trigger('submit')
    await waitFor(() => w.find('[data-test="setup-backup-codes"]').exists())
    await w.get('[data-test="setup-continue"]').trigger('click')
    await settle()
    // Les codes de secours restent affichés, et « Accéder à la console » sert de nouvel essai.
    expect(w.get('[data-test="setup-backup-codes"]').text()).toContain('code-1')
    expect(alerts(w)).toEqual([NETWORK])
    expect(w.find('[data-test="error-retry"]').exists()).toBe(false)
    expect(h.navigations).toEqual([])
  })

  it('déconnexion : ne fait pas croire qu’elle a eu lieu', async () => {
    requires({ id: 'u1', passwordChangeRequired: true })
    const w = await mountThenCut(AccountSetupPage)
    await w.get('[data-test="setup-sign-out"]').trigger('click')
    await settle()
    expect(h.calls).toContain('signOut')
    expect(alerts(w)).toEqual([NETWORK])
    expect(h.navigations).toEqual([])
  })
})

describe('Paramètres › Sécurité, réseau coupé', () => {
  const dialog = () => document.body.querySelector<HTMLElement>('[role="dialog"]')
  const dialogAlerts = () => [...(dialog()?.querySelectorAll('[role="alert"]') ?? [])].map((a) => a.textContent?.trim())
  const button = (root: ParentNode, label: string) => [...root.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label).at(-1)!

  async function open(w: Wrapper, label: string) {
    w.findAll('button').find((b) => b.text() === label)!.element.click()
    await waitFor(() => !!dialog()?.querySelector('input'))
  }
  async function fill(values: string[]) {
    const inputs = [...dialog()!.querySelectorAll<HTMLInputElement>('input[type="password"]')]
    values.forEach((value, i) => {
      inputs[i]!.value = value
      inputs[i]!.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await settle()
  }

  it('changement de mot de passe : le dit dans la fenêtre, qui reste ouverte', async () => {
    const w = await mountThenCut(SecurityPage, { route: '/settings/security' })
    await open(w, 'Modifier')
    await fill(['Ancien-mot2passe!', 'Nouveau-mot2passe!', 'Nouveau-mot2passe!'])
    dialog()!.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
    await settle()
    expect(h.calls).toEqual(['changePassword'])
    expect(dialogAlerts()).toEqual([NETWORK])
    expect(h.toasts).toEqual([])
  })

  it.each([
    ['activation', {}, 'Activer', 'Continuer', 'enable'],
    ['désactivation', { twoFactorEnabled: true }, 'Désactiver la double authentification', 'Désactiver la double authentification', 'disable'],
    ['nouveaux codes de secours', { twoFactorEnabled: true }, 'Régénérer', 'Continuer', 'generateBackupCodes'],
  ])('double authentification, %s : le dit dans la fenêtre et rend le bouton', async (_name, user, opener, primary, call) => {
    h.session.value = { data: { user } }
    const w = await mountThenCut(SecurityPage, { route: '/settings/security' })
    await open(w, opener)
    await fill(['Nouveau-mot2passe!'])
    button(dialog()!, primary).click()
    await settle()
    expect(h.calls).toEqual([call])
    expect(dialogAlerts()).toEqual([NETWORK])
    expect(button(dialog()!, primary).disabled).toBe(false)
    expect(h.toasts).toEqual([])
  })
})
