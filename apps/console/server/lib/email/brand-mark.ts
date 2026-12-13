// Logo des courriels : un PNG servi par la console elle-même, à l'URL de base de l'installation
// (`BETTER_AUTH_URL`), jamais à une adresse en dur (#138 : une console auto-hébergée ne charge rien depuis
// notre domaine). Ni SVG ni `data:` (Gmail et Outlook les ignorent), ni pièce jointe.
//
// Depuis le lot 5 de la marque PALMI (#166), le logo PALMI (`public/brand/palmi-logo-email.png`, 144 px de
// large affiché en 72, fond opaque du courriel, produit par `emails/build-logo.sh`) est servi sous le
// préfixe `/brand`, déjà hors listes d'IP depuis le lot 2 (download-page-exemptions.ts, Caddyfile) : le
// proxy d'images d'un webmail le récupère depuis ses propres adresses. Aucune nouvelle exemption.

/** Ancien signe « hub » : toujours servi et exempté, pour les courriels déjà envoyés. */
export const BRAND_MARK_PATH = '/email/rmm-hub.png'

/** Logo PALMI des courriels, sous le préfixe `/brand` exempté des listes d'IP. */
export const EMAIL_LOGO_PATH = '/brand/palmi-logo-email.png'

/** Adresse du logo pour une console servie à `baseUrl` (origine de `BETTER_AUTH_URL`). */
export function brandMarkUrl(baseUrl: string): string {
  return `${new URL(baseUrl).origin}${EMAIL_LOGO_PATH}`
}
