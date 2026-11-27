// Écran « Utilisateurs » : état de la double authentification d'un membre. Le serveur ne le révèle
// qu'aux rôles qui administrent les membres (server/lib/console-queries.ts) ; pour les autres
// (lecteurs, techniciens) il vaut `null` : l'état est inconnu, pas « non activée ».

export type TwoFactorState = 'on' | 'off' | 'unknown'

export function twoFactorState(enabled: boolean | null | undefined): TwoFactorState {
  if (enabled === true) return 'on'
  if (enabled === false) return 'off'
  return 'unknown'
}

/** Clé de traduction du libellé (`users.twoFactor.*`). */
export const twoFactorKey = (enabled: boolean | null | undefined): string => `users.twoFactor.${twoFactorState(enabled)}`
