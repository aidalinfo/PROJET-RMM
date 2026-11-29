// Facturation (lot 12) : ce que le serveur et l'écran partagent pour reconnaître une erreur de Stripe.

/**
 * Code d'erreur donné par la console à un refus de Stripe dû à la configuration du PORTAIL CLIENT
 * (changement d'offre désactivé, aucune configuration enregistrée…). Stripe ne renvoie pas de code
 * pour ces refus, seulement un message : voir `isPortalConfigurationMessage`.
 */
export const PORTAL_CONFIGURATION_ERROR = 'STRIPE_PORTAL_CONFIGURATION'

// Messages de Stripe observés en recette (mode test) :
// « This subscription cannot be updated because the subscription update feature in the portal
//   configuration is disabled. »
// « No configuration provided and your test mode default configuration has not been created. Provide a
//   configuration or create your default by saving your customer portal settings… »
const PORTAL_CONFIGURATION_PATTERN = /portal configuration|customer portal settings|no configuration provided/i

/** Le message d'erreur de Stripe désigne-t-il la configuration du portail client ? */
export function isPortalConfigurationMessage(message: unknown): boolean {
  return typeof message === 'string' && PORTAL_CONFIGURATION_PATTERN.test(message)
}
