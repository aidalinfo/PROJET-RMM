// Signe de la marque dans les courriels : l'icône « hub » de la console (AppLogo.vue), en blanc, posée
// sur le carré accent #156cdd dessiné par EmailShell.vue. Ni SVG ni `data:` (Gmail et Outlook les
// ignorent), ni pièce jointe (#138) : un PNG servi par la console elle-même
// (apps/console/public/email/rmm-hub.png), à l'URL de base de l'installation (`BETTER_AUTH_URL`), jamais
// à une adresse en dur (consigne de Killian, #138 : une console auto-hébergée ne charge rien depuis
// notre domaine). Le proxy d'images d'un webmail (Gmail, Outlook) le récupère depuis ses propres
// adresses : ce chemin exact est donc hors listes d'IP (00.ip-filter.ts, Caddyfile `@denied`).
// PNG 60×60 (affiché en 20×20) rendu depuis le tracé `hub-outline` de Material Symbols (Apache-2.0,
// voir NOTICE). Images bloquées ou console injoignable : le carré bleu, le texte alternatif et le nom
// restent.

/** Chemin du signe sur la console ; exempté tel quel, sans préfixe, des listes d'IP. */
export const BRAND_MARK_PATH = '/email/rmm-hub.png'

/** Adresse du signe pour une console servie à `baseUrl` (origine de `BETTER_AUTH_URL`). */
export function brandMarkUrl(baseUrl: string): string {
  return `${new URL(baseUrl).origin}${BRAND_MARK_PATH}`
}
