// Validation des écrans d'authentification dans la charte (#125, arbitrage du 9 décembre 2026) : connexion,
// mot de passe oublié, nouveau mot de passe, invitation et double authentification. Les formulaires sont en
// `novalidate` (pas de bulle du navigateur) ; chaque fonction rend la clé i18n du message affiché sous le
// champ, ou `null`. Le serveur reste juge du fond (compte, code, solidité du mot de passe).
import { nextTick } from 'vue'

/** Longueur minimale d'un mot de passe, alignée sur Better Auth (server/auth.ts). */
export const MIN_PASSWORD_LENGTH = 12

/** Forme minimale d'une adresse (celle du navigateur) : quelque chose, « @ », un domaine. */
const EMAIL_SHAPE = /^[^\s@]+@[^\s@]+$/

export function emailProblem(value: string): string | null {
  const v = value.trim()
  if (!v) return 'auth.validation.emailRequired'
  return EMAIL_SHAPE.test(v) ? null : 'auth.validation.emailInvalid'
}

export function passwordProblem(value: string): string | null {
  return value ? null : 'auth.validation.passwordRequired'
}

export function personNameProblem(value: string): string | null {
  return value.trim() ? null : 'auth.validation.nameRequired'
}

/** Nouveau mot de passe (réinitialisation, invitation). */
export function newPasswordProblem(value: string): string | null {
  if (!value) return 'auth.validation.passwordRequired'
  return value.length >= MIN_PASSWORD_LENGTH ? null : 'auth.reset.tooShort'
}

export function confirmProblem(password: string, confirm: string): string | null {
  if (!confirm) return 'auth.validation.confirmRequired'
  return password === confirm ? null : 'auth.reset.mismatch'
}

/** Code de l'application d'authentification : 6 chiffres (espaces tolérés) ; code de secours : non vide. */
export function codeProblem(value: string, backup: boolean): string | null {
  const v = value.trim()
  if (!v) return backup ? 'auth.validation.backupRequired' : 'auth.validation.codeRequired'
  if (backup) return null
  return /^\d{6}$/.test(v.replace(/\s/g, '')) ? null : 'auth.validation.codeFormat'
}

/** Donne le focus au premier champ en erreur du formulaire (après le rendu des messages). */
export async function focusFirstInvalid(form: HTMLElement | null | undefined): Promise<void> {
  await nextTick()
  form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus()
}
