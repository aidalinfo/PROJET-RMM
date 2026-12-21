// Issue #315 : règles des actions d'administration sur un membre (décision pure), exigences de compte,
// garde des routes de la console et courriel de notification. Le parcours réel (Better Auth, PostgreSQL,
// verrou, audit) est dans tests/integration/member-admin.spec.ts.
import { describe, expect, it } from 'vitest'

import { ACCOUNT_SETUP_PATH, pendingAccountRequirements } from '../../shared/account-requirements'
import { isAccountGuardedPath } from '../../server/lib/account-guard'
import { ACCOUNT_SETUP_PATHS, MEMBER_ADMIN_REAUTH_SECONDS } from '../../server/lib/auth'
import { accountNoticeMail } from '../../server/lib/mail-templates'
import {
  ACCOUNT_WIDE_ACTIONS,
  decideMemberAction,
  isMemberAction,
  MEMBER_ACTION_AUDIT,
  MEMBER_ACTIONS,
  STEP_UP_ACTIONS,
  type MemberActionContext,
  type MemberActionTarget,
} from '../../server/lib/member-admin'

const NOW = 1_800_000_000

function target(over: Partial<MemberActionTarget> = {}): MemberActionTarget {
  return { userId: 'u-target', role: 'technician', disabled: false, twoFactorEnabled: true, otherOrganizations: 0, instanceAdmin: false, ...over }
}

function ctx(over: Partial<MemberActionContext> = {}): MemberActionContext {
  return { action: 'disable', actorUserId: 'u-actor', actorRole: 'admin', actorDisabled: false, target: target(), activeOwners: 1, authTime: NOW - 60, nowSeconds: NOW, ...over }
}

describe('decideMemberAction', () => {
  it('permet à un administrateur et à un propriétaire chaque action sur un technicien', () => {
    for (const action of MEMBER_ACTIONS) {
      const t = target({ disabled: action === 'enable' })
      expect(decideMemberAction(ctx({ action, target: t })), action).toEqual({ ok: true })
      expect(decideMemberAction(ctx({ action, target: t, actorRole: 'owner' })), action).toEqual({ ok: true })
    }
  })

  it('refuse les rôles qui ne gèrent pas les membres, un non-membre et un acteur désactivé', () => {
    for (const actorRole of ['technician', 'viewer', null, 'inconnu']) {
      expect(decideMemberAction(ctx({ actorRole }))).toEqual({ ok: false, status: 403, code: 'FORBIDDEN' })
    }
    expect(decideMemberAction(ctx({ actorDisabled: true }))).toEqual({ ok: false, status: 403, code: 'FORBIDDEN' })
    // Rôles multiples (format de Better Auth) : un des rôles suffit.
    expect(decideMemberAction(ctx({ actorRole: 'viewer,admin' }))).toEqual({ ok: true })
  })

  it("membre introuvable dans l'organisation active : 404", () => {
    expect(decideMemberAction(ctx({ target: null }))).toEqual({ ok: false, status: 404, code: 'MEMBER_NOT_FOUND' })
  })

  it('jamais sur soi-même', () => {
    for (const action of MEMBER_ACTIONS) {
      expect(decideMemberAction(ctx({ action, target: target({ userId: 'u-actor' }) }))).toEqual({ ok: false, status: 403, code: 'CANNOT_ACT_ON_SELF' })
    }
  })

  it('seul un propriétaire agit sur un propriétaire', () => {
    expect(decideMemberAction(ctx({ target: target({ role: 'owner' }), activeOwners: 2 }))).toEqual({ ok: false, status: 403, code: 'ONLY_OWNER_MANAGES_OWNERS' })
    expect(decideMemberAction(ctx({ target: target({ role: 'admin,owner' }), activeOwners: 2 }))).toEqual({ ok: false, status: 403, code: 'ONLY_OWNER_MANAGES_OWNERS' })
    expect(decideMemberAction(ctx({ actorRole: 'owner', target: target({ role: 'owner' }), activeOwners: 2 }))).toEqual({ ok: true })
  })

  it('jamais désactiver le dernier propriétaire actif', () => {
    expect(decideMemberAction(ctx({ actorRole: 'owner', target: target({ role: 'owner' }), activeOwners: 1 }))).toEqual({ ok: false, status: 409, code: 'LAST_OWNER' })
    // Les autres actions restent possibles sur lui.
    expect(decideMemberAction(ctx({ action: 'require-two-factor', actorRole: 'owner', target: target({ role: 'owner' }), activeOwners: 1 }))).toEqual({ ok: true })
  })

  it("contrôle l'état : déjà désactivé, pas désactivé, pas de 2FA à réinitialiser", () => {
    expect(decideMemberAction(ctx({ target: target({ disabled: true }) }))).toEqual({ ok: false, status: 409, code: 'MEMBER_ALREADY_DISABLED' })
    expect(decideMemberAction(ctx({ action: 'enable' }))).toEqual({ ok: false, status: 409, code: 'MEMBER_NOT_DISABLED' })
    expect(decideMemberAction(ctx({ action: 'reset-two-factor', target: target({ twoFactorEnabled: false }) }))).toEqual({ ok: false, status: 409, code: 'TWO_FACTOR_NOT_ENABLED' })
  })

  it("cloisonnement : ce qui affaiblit ou coupe le compte entier est refusé sur un compte d'une autre organisation ou de l'instance", () => {
    expect([...ACCOUNT_WIDE_ACTIONS].sort()).toEqual(['reset-two-factor', 'revoke-sessions'])
    for (const action of ACCOUNT_WIDE_ACTIONS) {
      expect(decideMemberAction(ctx({ action, target: target({ otherOrganizations: 1 }) }))).toEqual({ ok: false, status: 409, code: 'ACCOUNT_MANAGED_ELSEWHERE' })
      expect(decideMemberAction(ctx({ action, target: target({ instanceAdmin: true }) }))).toEqual({ ok: false, status: 409, code: 'ACCOUNT_MANAGED_ELSEWHERE' })
    }
    // Le refus de cloisonnement passe avant l'état du compte : rien n'est dit de la 2FA d'un compte géré ailleurs.
    expect(decideMemberAction(ctx({ action: 'reset-two-factor', target: target({ otherOrganizations: 1, twoFactorEnabled: false }) }))).toEqual({ ok: false, status: 409, code: 'ACCOUNT_MANAGED_ELSEWHERE' })
    // Désactiver porte sur l'appartenance ; exiger 2FA ou mot de passe, envoyer un lien : renforcent le compte.
    for (const action of ['disable', 'require-two-factor', 'require-password-change', 'send-password-reset'] as const) {
      expect(decideMemberAction(ctx({ action, target: target({ otherOrganizations: 3 }) })), action).toEqual({ ok: true })
    }
  })

  it("actions sensibles : preuve d'identité de moins de 15 minutes", () => {
    expect([...STEP_UP_ACTIONS].sort()).toEqual(['disable', 'enable', 'require-password-change', 'reset-two-factor'])
    for (const action of MEMBER_ACTIONS) {
      const base = { action, target: target({ disabled: action === 'enable' }) }
      const stale = decideMemberAction(ctx({ ...base, authTime: NOW - MEMBER_ADMIN_REAUTH_SECONDS - 1 }))
      const unknown = decideMemberAction(ctx({ ...base, authTime: null }))
      const fresh = decideMemberAction(ctx({ ...base, authTime: NOW - MEMBER_ADMIN_REAUTH_SECONDS }))
      if (STEP_UP_ACTIONS.has(action)) {
        expect(stale, action).toEqual({ ok: false, status: 403, code: 'REAUTH_REQUIRED' })
        expect(unknown, action).toEqual({ ok: false, status: 403, code: 'REAUTH_REQUIRED' })
      } else {
        expect(stale, action).toEqual({ ok: true })
      }
      expect(fresh, action).toEqual({ ok: true })
    }
  })

  it("les refus de droits passent avant la demande de preuve d'identité", () => {
    expect(decideMemberAction(ctx({ actorRole: 'viewer', authTime: null }))).toEqual({ ok: false, status: 403, code: 'FORBIDDEN' })
    expect(decideMemberAction(ctx({ target: target({ userId: 'u-actor' }), authTime: null }))).toEqual({ ok: false, status: 403, code: 'CANNOT_ACT_ON_SELF' })
  })

  it('chaque action a son action d’audit, famille `member`', () => {
    for (const action of MEMBER_ACTIONS) expect(MEMBER_ACTION_AUDIT[action]).toMatch(/^member\.[a-z_.]+$/)
    expect(new Set(Object.values(MEMBER_ACTION_AUDIT)).size).toBe(MEMBER_ACTIONS.length)
    expect(isMemberAction('disable')).toBe(true)
    expect(isMemberAction('ban')).toBe(false)
    expect(isMemberAction(undefined)).toBe(false)
  })
})

describe('exigences de compte', () => {
  it('mot de passe à changer, 2FA exigée et pas encore activée', () => {
    expect(pendingAccountRequirements(null)).toEqual([])
    expect(pendingAccountRequirements({})).toEqual([])
    expect(pendingAccountRequirements({ passwordChangeRequired: true })).toEqual(['password'])
    expect(pendingAccountRequirements({ twoFactorRequired: true, twoFactorEnabled: false })).toEqual(['two-factor'])
    expect(pendingAccountRequirements({ twoFactorRequired: true, twoFactorEnabled: true })).toEqual([])
    expect(pendingAccountRequirements({ passwordChangeRequired: true, twoFactorRequired: true })).toEqual(['password', 'two-factor'])
    // Valeur non booléenne (colonne vide d'un compte ancien) : aucune exigence.
    expect(pendingAccountRequirements({ passwordChangeRequired: null, twoFactorRequired: 'true' })).toEqual([])
    expect(ACCOUNT_SETUP_PATH).toBe('/account-setup')
  })

  it("chemins de Better Auth ouverts pendant une exigence : la remplir, lire sa session, se déconnecter ; jamais le jeton ni l'organisation", () => {
    for (const path of ['/change-password', '/two-factor/enable', '/two-factor/verify-totp', '/get-session', '/sign-out']) expect(ACCOUNT_SETUP_PATHS.has(path), path).toBe(true)
    for (const path of ['/token', '/organization/set-active', '/organization/invite-member', '/two-factor/disable', '/update-user', '/oauth2/authorize']) expect(ACCOUNT_SETUP_PATHS.has(path), path).toBe(false)
  })

  it('garde des routes de la console : tout /api/console/**, chemins détournés compris', () => {
    expect(isAccountGuardedPath('/api/console/members')).toBe(true)
    expect(isAccountGuardedPath('/API/Console/members?x=1')).toBe(true)
    expect(isAccountGuardedPath('/%61pi/console/members')).toBe(true)
    expect(isAccountGuardedPath('/api/public/lead')).toBe(false)
    expect(isAccountGuardedPath('/api/auth/get-session')).toBe(false)
  })
})

describe('courriel de notification', () => {
  const base = 'https://console.exemple.test'

  it("en français et en anglais, lien sur l'URL de base de l'installation, organisation et auteur nommés", () => {
    for (const kind of ['disabled', 'enabled', 'twoFactorRequired', 'twoFactorReset', 'passwordChangeRequired'] as const) {
      const fr = accountNoticeMail('fr', kind, 'ana@exemple.test', 'Ana', 'Clinique <Nord>', 'Bruno', `${base}/login`)
      const en = accountNoticeMail('en', kind, 'ana@exemple.test', 'Ana', 'Clinique <Nord>', 'Bruno', `${base}/login`)
      for (const mail of [fr, en]) {
        expect(mail.to).toBe('ana@exemple.test')
        expect(mail.text).toContain(`${base}/login`)
        expect(mail.text).toContain('Bruno')
        expect(mail.text).toContain('Clinique <Nord>')
        expect(mail.html).toContain(`href="${base}/login"`)
        // Saisies échappées dans le HTML, aucun jeton laissé.
        expect(mail.html).toContain('Clinique &lt;Nord&gt;')
        expect(mail.html).not.toMatch(/\[\[\w+\]\]/)
      }
      expect(fr.subject).not.toBe(en.subject)
      expect(fr.html).toContain('lang="fr"')
      expect(en.html).toContain('lang="en"')
    }
  })
})
