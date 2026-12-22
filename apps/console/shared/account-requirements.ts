// Exigences posées sur un compte par un administrateur d'organisation (issue #315, ADR 0038) : tant
// qu'elles ne sont pas remplies, la personne ne fait rien d'autre que les remplir.
//
// - `password` : changement de mot de passe obligatoire (`user.passwordChangeRequired`), levé par un
//   changement ou une réinitialisation réussis ;
// - `two-factor` : double authentification exigée (`user.twoFactorRequired`) et pas encore activée. Le
//   drapeau reste posé une fois la 2FA activée : la désactiver remet le compte en attente.
//
// Lu par la garde de Better Auth et le jeton de la couture (serveur), par la garde des routes Nitro et par
// le middleware de navigation (client) : une seule règle.

export type AccountRequirement = 'password' | 'two-factor'

export interface RequirementFields {
  passwordChangeRequired?: unknown
  twoFactorRequired?: unknown
  twoFactorEnabled?: unknown
}

/** Exigences en attente, dans l'ordre où la page « Sécuriser mon compte » les présente. */
export function pendingAccountRequirements(user: RequirementFields | null | undefined): AccountRequirement[] {
  if (!user) return []
  const pending: AccountRequirement[] = []
  if (user.passwordChangeRequired === true) pending.push('password')
  if (user.twoFactorRequired === true && user.twoFactorEnabled !== true) pending.push('two-factor')
  return pending
}

/** Page où la console envoie un compte qui a des exigences en attente. */
export const ACCOUNT_SETUP_PATH = '/account-setup'
