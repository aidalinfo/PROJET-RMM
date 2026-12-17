// Page publique de téléchargement de l'agent Android (ADR 0027, point 2 ; décision du commanditaire du
// 2026-12-02 : « Exempter la page ») : ouverte depuis un téléphone sur réseau mobile, elle échappe à la
// liste d'IP de l'instance et à celle de l'organisation, comme le webhook Stripe et le MCP (ADR 0018).
// Elle ne donne que l'APK courant, derrière un identifiant de 192 bits et un mot de passe facultatif
// (essais limités), par un lien de 10 minutes ; jamais un jeton d'enrôlement.
//
// Exemptés, et eux seuls : la page `/d/<identifiant>`, ses deux appels à l'API Rust, le lien `rmm_apk_…`
// et les fichiers que charge réellement la page (relevés sur le build de production : `/_nuxt/…`, dont
// `builds/latest.json` et `builds/meta/…`, les polices `/fonts/…`, les icônes servies par Nitro
// `/api/_nuxt_icon/…`, et depuis la marque PALMI (#166, lot 2) le logo `/brand/…` et les icônes d'onglet
// `/favicon.svg`, `/favicon.ico` et `/apple-touch-icon.png`). La console est une SPA : pas de `_payload.json`, et les messages i18n sont
// dans le bundle. Restent filtrés `/api/v1/download-page` et `/download-page/regenerate` (membres),
// `/api/auth/get-session` (la garde de navigation ne l'appelle pas sur `/d/`) et tout le reste.
// Même liste dans le Caddyfile (`@denied`) ; à reporter à l'entrée Traefik du cluster.

/** Identifiant de page : 24 octets aléatoires en base64url sans remplissage (`plausible_slug` du Rust). */
const SLUG = '[A-Za-z0-9_-]{32}'
/** Lien de téléchargement : `rmm_apk_` + 256 bits en base64url (`download_links.rs`). */
const APK_TOKEN = 'rmm_apk_[A-Za-z0-9_-]{43}'

/** Chemins exacts, ancrés et sensibles à la casse ; testés sur un chemin déjà normal seulement. */
export const DOWNLOAD_PAGE_IP_EXEMPT_PATTERNS: readonly RegExp[] = [
  new RegExp(`^/d/${SLUG}$`),
  new RegExp(`^/api/v1/download-pages/${SLUG}(?:/link)?$`),
  new RegExp(`^/api/v1/agent-downloads/${APK_TOKEN}$`),
]

/** Fichiers statiques de l'interface (aucune donnée) : préfixes (dont les logos `/brand/…`), et les icônes d'onglet. */
export const DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES: readonly string[] = ['/_nuxt', '/fonts', '/api/_nuxt_icon', '/brand']
export const DOWNLOAD_PAGE_IP_EXEMPT_PATHS: readonly string[] = ['/favicon.svg', '/favicon.ico', '/apple-touch-icon.png']

/**
 * Formulaires du site public (issue #205) : `POST /api/public/lead`, appelé depuis le navigateur de
 * visiteurs inconnus, donc hors liste d'IP de l'instance. Protégé par l'origine, le champ piège, la limite
 * de débit et la validation (server/lib/lead.ts) ; sans `BREVO_API_KEY`, il répond 503. Chemin exact, aussi
 * dans le Caddyfile (`@denied`).
 */
export const LEAD_IP_EXEMPT_PATH = '/api/public/lead'
/** Défi ALTCHA du même formulaire (server/lib/altcha.ts) : même exemption, même Caddyfile. */
export const ALTCHA_IP_EXEMPT_PATH = '/api/public/altcha-challenge'
export const LEAD_IP_EXEMPT_PATHS: readonly string[] = [LEAD_IP_EXEMPT_PATH, ALTCHA_IP_EXEMPT_PATH]
