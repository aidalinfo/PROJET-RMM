// Issue #315 : fiche d'un membre (page Utilisateurs) et page « Sécuriser mon compte », rendues réellement.
// Le serveur est simulé : ses règles sont prouvées par tests/integration/member-admin.spec.ts.
import { mockNuxtImport, registerEndpoint } from '@nuxt/test-utils/runtime'
import { createError } from 'h3'
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from 'vitest'

import { getRmmApiToken, resetRmmApiToken } from '~/composables/useRmmApi'
import AccountSetupPage from '~/pages/account-setup.vue'
import UsersPage from '~/pages/users.vue'

import { mount, resetApp, settle, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    navigations: [] as unknown[],
    toasts: [] as { title?: string; description?: string }[],
    /** Session vue par `useSession` : jamais rafraîchie ici, comme lors de la course avec `refetch()`. */
    session: ref<{ data: { user: Record<string, unknown> } }>({ data: { user: {} } }),
    /** Compte tel que le serveur le connaît (`getSession`). */
    account: {} as Record<string, unknown>,
    me: ref<Record<string, unknown>>({ id: 'u1' }),
    role: ref('owner'),
    org: ref('org1'),
    organization: ref({ data: { name: 'Clinique Nord' } }),
    members: [] as Record<string, unknown>[],
    actions: [] as string[],
    respond: (() => ({ ok: true, notified: true })) as () => unknown,
    /** Appels à Better Auth (rôle, invitation) ; refusés tant que l'identité n'est pas confirmée. */
    calls: [] as string[],
    fresh: true,
  }
})

mockNuxtImport('navigateTo', () => (to: unknown) => {
  h.navigations.push(to)
})
mockNuxtImport('useToast', () => () => ({ add: (toast: { title?: string; description?: string }) => h.toasts.push(toast) }))
mockNuxtImport('useConsole', () => () => ({
  user: h.me,
  role: h.role,
  activeOrganizationId: h.org,
  activeOrganization: h.organization,
  allowed: () => true,
}))
vi.mock('~/utils/auth-client', () => ({
  authClient: {
    useSession: () => h.session,
    getSession: async () => ({ data: { user: h.account, session: {} } }),
    signOut: async () => ({ data: { success: true }, error: null }),
    changePassword: async () => {
      h.account = { ...h.account, passwordChangeRequired: false }
      return { data: {}, error: null }
    },
    organization: {
      listInvitations: async () => ({ data: [], error: null }),
      updateMemberRole: async (input: { memberId: string; role: string }) => {
        h.calls.push(`role ${input.memberId} ${input.role}`)
        return h.fresh ? { data: {}, error: null } : { data: null, error: { code: 'REAUTH_REQUIRED', status: 403 } }
      },
      inviteMember: async (input: { email: string; role: string }) => {
        h.calls.push(`invite ${input.email} ${input.role}`)
        return h.fresh ? { data: {}, error: null } : { data: null, error: { code: 'REAUTH_REQUIRED', status: 403 } }
      },
    },
    twoFactor: {
      enable: async () => ({ data: { totpURI: 'otpauth://totp/x?secret=ABCDEFGH', backupCodes: ['code-1', 'code-2'] }, error: null }),
      verifyTotp: async () => {
        h.account = { ...h.account, twoFactorEnabled: true }
        h.fresh = true
        return { data: {}, error: null }
      },
    },
  },
}))
registerEndpoint('/api/console/members', () => h.members)
registerEndpoint('/api/console/members/m2/actions', {
  method: 'POST',
  handler: () => {
    h.actions.push('m2')
    return h.respond()
  },
})

// Jeton d'API valable 5 min, donc gardé en mémoire : un nouveau n'est demandé qu'après remise à zéro.
let issuedTokens = 0
registerEndpoint('/api/auth/token', () => {
  const iat = Math.floor(Date.now() / 1000)
  return { token: `e30.${btoa(JSON.stringify({ iat, exp: iat + 300, n: ++issuedTokens }))}.x` }
})

const PAUL = { memberId: 'm2', userId: 'u2', name: 'Paul Martin', email: 'paul@exemple.fr', role: 'technician', twoFactorEnabled: false, joinedAt: '2026-12-01T09:00:00Z', lastSignInAt: null, disabled: false, membershipDisabled: false, twoFactorRequired: false, passwordChangeRequired: false }

const inBody = (name: string) => document.body.querySelector<HTMLElement>(`[data-test="${name}"]`)
const dialogs = () => [...document.body.querySelectorAll<HTMLElement>('[role="dialog"]')]
const confirmation = (title: string) => dialogs().find((d) => d.textContent?.includes(title))

beforeEach(async () => {
  await resetApp()
  Object.assign(h, { navigations: [], toasts: [], actions: [], calls: [], fresh: true, members: [{ ...PAUL }], respond: () => ({ ok: true, notified: true }), account: {} })
  h.me.value = { id: 'u1' }
})
afterEach(resetApp)

async function openPaul() {
  const w = await mount(UsersPage)
  await waitFor(() => w.text().includes('Paul Martin'))
  const row = w.findAll('.rmm-list__row').find((r) => r.text().includes('Paul Martin'))
  await row!.trigger('click')
  await waitFor(() => !!inBody('member-actions'))
}

async function confirmAction(action: string, title: string, label: string) {
  inBody(`member-action-${action}`)!.click()
  await waitFor(() => !!confirmation(title))
  const button = [...confirmation(title)!.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label).at(-1)
  button!.click()
  await waitFor(() => h.actions.length > 0)
  await settle(10)
}

describe('fiche d’un membre', () => {
  it('administrateur sans 2FA, connexion trop ancienne : la confirmation se ferme et « Me reconnecter » est visible', async () => {
    h.respond = () => {
      throw createError({ statusCode: 403, data: { code: 'REAUTH_REQUIRED' } })
    }
    await openPaul()
    // Le bandeau est en bas de la fiche : elle défile jusqu'à lui.
    const scrolled: { reauth: boolean; hidden: boolean }[] = []
    const original = Element.prototype.scrollIntoView
    Element.prototype.scrollIntoView = function (this: HTMLElement) {
      if (this.dataset?.test === 'drawer-notice') scrolled.push({ reauth: !!this.querySelector('[data-test="member-reauth-button"]'), hidden: this.style.display === 'none' })
    }
    onTestFinished(() => {
      Element.prototype.scrollIntoView = original
    })
    await confirmAction('disable', 'Désactiver l’accès de Paul Martin ?', 'Désactiver l’accès')
    await waitFor(() => !!inBody('member-reauth-button'))
    expect(scrolled).toEqual([{ reauth: true, hidden: false }])
    await waitFor(() => !confirmation('Désactiver l’accès de Paul Martin ?') || confirmation('Désactiver l’accès de Paul Martin ?')!.dataset.state === 'closed')
  })

  it('déconnexion des sessions : aucun courriel prévu, aucun échec annoncé ; envoi raté : annoncé', async () => {
    h.respond = () => ({ ok: true, notified: null })
    await openPaul()
    await confirmAction('revoke-sessions', 'Déconnecter toutes les sessions de Paul Martin ?', 'Déconnecter toutes les sessions')
    await waitFor(() => h.toasts.length === 1)
    expect(h.toasts[0]).toMatchObject({ title: 'Sessions de Paul Martin fermées' })
    expect(h.toasts[0]?.description).toBeUndefined()

    h.actions = []
    h.respond = () => ({ ok: true, notified: false })
    await waitFor(() => !!inBody('member-action-require-two-factor'))
    await confirmAction('require-two-factor', 'Exiger la double authentification pour Paul Martin ?', 'Exiger la double authentification')
    await waitFor(() => h.toasts.length === 2)
    expect(h.toasts[1]?.description).toBe('La personne n’a pas pu être prévenue par e-mail.')
  })

  it('compte banni par l’instance : pas de « Réactiver l’accès », que le serveur refuserait', async () => {
    h.members = [{ ...PAUL, disabled: true, membershipDisabled: false }]
    await openPaul()
    expect(inBody('member-action-enable')).toBeNull()
    expect(inBody('member-action-disable')).not.toBeNull()
  })
})

describe('jeton d’API en mémoire à la déconnexion', () => {
  async function cachedToken() {
    resetRmmApiToken()
    const token = await getRmmApiToken()
    expect(await getRmmApiToken()).toBe(token)
    return token
  }

  it('« Me reconnecter » remet à zéro le jeton', async () => {
    h.respond = () => {
      throw createError({ statusCode: 403, data: { code: 'REAUTH_REQUIRED' } })
    }
    await openPaul()
    await confirmAction('disable', 'Désactiver l’accès de Paul Martin ?', 'Désactiver l’accès')
    await waitFor(() => !!inBody('member-reauth-button'))
    const token = await cachedToken()
    inBody('member-reauth-button')!.click()
    await waitFor(() => h.navigations.length > 0)
    expect(await getRmmApiToken()).not.toBe(token)
  })

  it('« Se déconnecter » de « Sécuriser mon compte » remet à zéro le jeton', async () => {
    const w = await mount(AccountSetupPage)
    const token = await cachedToken()
    await w.get('[data-test="setup-sign-out"]').trigger('click')
    await waitFor(() => h.navigations.includes('/login'))
    expect(await getRmmApiToken()).not.toBe(token)
  })
})

describe('rôle et invitation : identité à confirmer', () => {
  const button = (label: string) => [...document.body.querySelectorAll('button')].filter((b) => b.textContent?.trim() === label).at(-1)!
  function choose(select: HTMLSelectElement, value: string) {
    select.value = value
    select.dispatchEvent(new Event('change', { bubbles: true }))
  }
  async function askRole(role: string) {
    await openPaul()
    choose(inBody('member-actions')!.parentElement!.querySelector('select')!, role)
    await settle()
    button('Enregistrer').click()
    await waitFor(() => h.calls.length === 1)
  }
  async function askInvite() {
    const w = await mount(UsersPage)
    await waitFor(() => w.text().includes('Paul Martin'))
    await w.get('[data-test="page-head"] button').trigger('click')
    await waitFor(() => !!document.body.querySelector('input[type="email"]'))
    const input = document.body.querySelector<HTMLInputElement>('input[type="email"]')!
    input.value = 'nouvelle@exemple.fr'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    choose([...document.body.querySelectorAll<HTMLSelectElement>('[role="dialog"] select')].at(-1)!, 'admin')
    await settle()
    button('Envoyer l’invitation').click()
    await waitFor(() => h.calls.length === 1)
  }
  async function enterCode() {
    await waitFor(() => !!inBody('member-step-up-code'))
    const code = inBody('member-step-up-code') as HTMLInputElement
    code.value = '123456'
    code.dispatchEvent(new Event('input', { bubbles: true }))
    await settle()
    button('Confirmer').click()
    await waitFor(() => h.calls.length === 2)
  }

  it('changement de rôle : sans 2FA « Me reconnecter », avec 2FA le code puis le changement repart', async () => {
    h.fresh = false
    await askRole('viewer')
    await waitFor(() => !!inBody('member-reauth-button'))
    expect(h.toasts).toEqual([])

    await resetApp()
    Object.assign(h, { calls: [], fresh: false })
    h.me.value = { id: 'u1', twoFactorEnabled: true }
    await askRole('viewer')
    await enterCode()
    expect(h.calls).toEqual(['role m2 viewer', 'role m2 viewer'])
    await waitFor(() => h.toasts.length === 1)
  })

  it('invitation d’un administrateur : sans 2FA « Me reconnecter », avec 2FA le code puis l’envoi repart', async () => {
    h.fresh = false
    await askInvite()
    await waitFor(() => !!inBody('invite-reauth-button'))
    expect(h.toasts).toEqual([])

    await resetApp()
    Object.assign(h, { calls: [], fresh: false })
    h.me.value = { id: 'u1', twoFactorEnabled: true }
    await askInvite()
    await enterCode()
    expect(h.calls).toEqual(['invite nouvelle@exemple.fr admin', 'invite nouvelle@exemple.fr admin'])
    await waitFor(() => h.toasts.length === 1)
  })
})

describe('Sécuriser mon compte', () => {
  function requires(user: Record<string, unknown>) {
    h.account = user
    h.session.value = { data: { user: { ...user } } }
  }

  it('mot de passe changé : la personne quitte la page même si `useSession` est encore ancien', async () => {
    requires({ id: 'u1', passwordChangeRequired: true })
    const w = await mount(AccountSetupPage)
    await w.get('[data-test="setup-current-password"]').setValue('Ancien-mot2passe!')
    // L'actuel n'est pas accepté comme nouveau.
    await w.get('[data-test="setup-new-password"]').setValue('Ancien-mot2passe!')
    await w.get('[data-test="setup-confirm-password"]').setValue('Ancien-mot2passe!')
    expect(w.text()).toContain('Choisissez un mot de passe différent de l’actuel.')
    expect(w.get('[data-test="setup-password-submit"]').attributes('disabled')).toBeDefined()

    await w.get('[data-test="setup-new-password"]').setValue('Nouveau-mot2passe!')
    await w.get('[data-test="setup-confirm-password"]').setValue('Nouveau-mot2passe!')
    h.navigations = []
    await w.get('[data-test="setup-password"] form').trigger('submit')
    await waitFor(() => h.navigations.includes('/'))
  })

  it('mot de passe puis 2FA : l’étape suivante s’ouvre, et les codes de secours restent affichés jusqu’à « Continuer »', async () => {
    requires({ id: 'u1', passwordChangeRequired: true, twoFactorRequired: true, twoFactorEnabled: false })
    const w = await mount(AccountSetupPage)
    await w.get('[data-test="setup-current-password"]').setValue('Ancien-mot2passe!')
    await w.get('[data-test="setup-new-password"]').setValue('Nouveau-mot2passe!')
    await w.get('[data-test="setup-confirm-password"]').setValue('Nouveau-mot2passe!')
    h.navigations = []
    await w.get('[data-test="setup-password"] form').trigger('submit')
    await waitFor(() => w.find('[data-test="setup-two-factor-password"]').exists())
    await w.get('[data-test="setup-two-factor-password"]').setValue('Nouveau-mot2passe!')
    await w.get('[data-test="setup-two-factor"] form').trigger('submit')
    await waitFor(() => w.find('[data-test="setup-two-factor-code"]').exists())
    await w.get('[data-test="setup-two-factor-code"]').setValue('123456')
    await w.get('[data-test="setup-two-factor"] form').trigger('submit')
    await waitFor(() => w.find('[data-test="setup-backup-codes"]').exists())
    // La session se met à jour d'elle-même : l'écran des codes ne disparaît pas.
    h.session.value = { data: { user: { ...h.account } } }
    await settle()
    expect(w.get('[data-test="setup-backup-codes"]').text()).toContain('code-1')
    expect(h.navigations).toEqual([])
    await w.get('[data-test="setup-continue"]').trigger('click')
    await waitFor(() => h.navigations.includes('/'))
  })
})
