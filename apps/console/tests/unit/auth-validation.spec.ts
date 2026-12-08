// Validation des écrans d'authentification (#125, arbitrage du 9 décembre 2026) : clés i18n des messages
// affichés sous les champs, et chaque écran en `novalidate` avec ses messages de champ.
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

import { codeProblem, confirmProblem, emailProblem, personNameProblem, newPasswordProblem, passwordProblem } from '../../app/utils/auth-validation'

describe('auth-validation', () => {
  it('adresse : vide, incomplète, valide', () => {
    expect(emailProblem('  ')).toBe('auth.validation.emailRequired')
    expect(emailProblem('prenom.nom')).toBe('auth.validation.emailInvalid')
    expect(emailProblem(' prenom.nom@entreprise.fr ')).toBeNull()
  })

  it('mot de passe, nom, nouveau mot de passe et confirmation', () => {
    expect(passwordProblem('')).toBe('auth.validation.passwordRequired')
    expect(passwordProblem('x')).toBeNull()
    expect(personNameProblem(' ')).toBe('auth.validation.nameRequired')
    expect(newPasswordProblem('')).toBe('auth.validation.passwordRequired')
    expect(newPasswordProblem('court')).toBe('auth.reset.tooShort')
    expect(newPasswordProblem('douze-caract')).toBeNull()
    expect(confirmProblem('douze-caract', '')).toBe('auth.validation.confirmRequired')
    expect(confirmProblem('douze-caract', 'autre')).toBe('auth.reset.mismatch')
    expect(confirmProblem('douze-caract', 'douze-caract')).toBeNull()
  })

  it('code de double authentification : 6 chiffres ; code de secours non vide', () => {
    expect(codeProblem('', false)).toBe('auth.validation.codeRequired')
    expect(codeProblem('12345', false)).toBe('auth.validation.codeFormat')
    expect(codeProblem('123 456', false)).toBeNull()
    expect(codeProblem('', true)).toBe('auth.validation.backupRequired')
    expect(codeProblem('abcd-efgh', true)).toBeNull()
  })

  it.each([
    ['login/index.vue', ['login-email-error', 'login-password-error']],
    ['forgot-password/index.vue', ['forgot-email-error']],
    ['reset-password.vue', ['reset-password-error', 'reset-confirm-error']],
    ['invitation/[id].vue', ['invitation-name-error', 'invitation-password-error', 'invitation-confirm-error']],
    ['login/two-factor.vue', ['two-factor-code-error']],
  ])('%s : sans bulle du navigateur, message sous chaque champ, focus sur le premier en erreur', (file, ids) => {
    const src = readFileSync(new URL(`../../app/pages/${file}`, import.meta.url), 'utf8')
    expect(src).toMatch(/<form[^>]*\snovalidate[\s>]/)
    expect(src).toContain('focusFirstInvalid(form.value)')
    for (const id of ids) {
      expect(src).toContain(`<FieldError id="${id}"`)
      expect(src).toContain(`'${id}'`)
    }
  })
})
