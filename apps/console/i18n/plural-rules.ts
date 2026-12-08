// Règles de pluriel des fichiers de langue (« un appareil | {n} appareils »). En français, 0 et 1 prennent
// le singulier (« 0 appareil ») ; vue-i18n met le pluriel dès 0. L'anglais garde la règle par défaut.
type PluralRule = (choice: number, choicesLength: number, orgRule?: PluralRule) => number

const fr: PluralRule = (choice, choicesLength, orgRule) => {
  if (choicesLength !== 2) return orgRule ? orgRule(choice, choicesLength) : Math.min(Math.abs(choice), choicesLength - 1)
  return Math.abs(choice) < 2 ? 0 : 1
}

export const pluralRules: Record<string, PluralRule> = { fr }
