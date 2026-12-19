// Erreur de configuration de la console (valeur manquante ou invalide) : module à part, pour que les
// configurations de sous-systèmes (onboarding/config.ts) la lèvent sans dépendre de config.ts.
export class ConfigError extends Error {
  override name = 'ConfigError'
}
