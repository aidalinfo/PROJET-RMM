import { readFileSync } from 'node:fs'

const pkg = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')) as { version: string }

/**
 * En-têtes de sécurité de TOUTE la console (issue #23), repris par Caddy (deploy/compose/caddy/Caddyfile,
 * qui ajoute HSTS) :
 * - jamais dans un cadre (ancien et nouveau mécanismes) : un site tiers ne peut pas faire cliquer
 *   « Autoriser » sur l'écran de consentement du MCP, ni une action de la console (clickjacking) ;
 * - CSP limitée à ce qui ne dépend pas du contenu servi (`object-src`, `base-uri`) : une politique de
 *   scripts demanderait l'inventaire des besoins de Nuxt et du widget de retours, à part ;
 * - `nosniff` et une `Referrer-Policy` qui ne transmet que l'origine hors de la console.
 */
const CONTENT_SECURITY_POLICY = "frame-ancestors 'none'; object-src 'none'; base-uri 'self'"
const SECURITY_HEADERS = {
  'X-Frame-Options': 'DENY',
  'Content-Security-Policy': CONTENT_SECURITY_POLICY,
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'strict-origin-when-cross-origin',
}

// Console de la plateforme (CDC §4.6) : Nuxt 4, Nuxt UI 4, Better Auth dans Nitro.
// Application derrière authentification : pas de rendu serveur (§4.6.1, « le SSR n'est pas l'argument »).

export default defineNuxtConfig({
  compatibilityDate: '2026-11-01',
  ssr: false,
  devtools: { enabled: false },
  telemetry: false,
  // Projet Maizzle des courriels, compilé à part (`pnpm email:build`) : hors du build et du typecheck Nuxt.
  ignore: ['emails/**'],
  modules: ['@nuxt/ui', '@nuxtjs/i18n'],
  css: ['~/assets/css/main.css'],
  app: {
    head: {
      htmlAttrs: { lang: 'fr' },
      // Icônes d'onglet PALMI (spec #166, § 3) : le favicon SVG du kit, plus `favicon.ico` et
      // `apple-touch-icon.png` produits par scripts/brand-icons.mjs. Pas de manifeste en v1.
      link: [
        { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' },
        { rel: 'icon', href: '/favicon.ico', sizes: '16x16 32x32 48x48' },
        { rel: 'apple-touch-icon', href: '/apple-touch-icon.png', sizes: '180x180' },
      ],
    },
  },
  runtimeConfig: {
    public: {
      // Base de l'API Rust (CDC C.4). Vide = même origine : le proxy inverse route
      // console.<domaine>/api/v1 vers le service Rust. Surchargée par NUXT_PUBLIC_RMM_API_BASE.
      rmmApiBase: '',
      appVersion: pkg.version,
      // Feedback Hub, facultatif (app/utils/feedback.ts, docs/exploitation/feedback.md) : vide = désactivé.
      // NUXT_PUBLIC_FEEDBACK_ENDPOINT, _PROJECT_KEY, _SCRIPT_URL et _ACTIVATION (`query` par défaut).
      feedback: { endpoint: '', projectKey: '', scriptUrl: '', activation: '' },
      // Pages juridiques du service hébergé (app/utils/legal.ts, docs/exploitation/pages-juridiques.md) :
      // URL de base de la page publique qui les sert (NUXT_PUBLIC_LEGAL_BASE_URL). Vide = aucun lien.
      legal: { baseUrl: '' },
      // Code source correspondant (AGPL-3.0 § 6(d) et § 13, app/utils/source-code.ts). AUCUN dépôt par défaut : les
      // trois variables sont posées par la construction de l'image console (build/console/Dockerfile, workflows),
      // jamais déduites de la version affichée :
      //   NUXT_PUBLIC_SOURCE_REPOSITORY  dépôt du code construit (https seulement) : le dépôt du run, fork compris ;
      //   NUXT_PUBLIC_SOURCE_COMMIT      SHA exact du commit construit (40 hexadécimaux) ;
      //   NUXT_PUBLIC_SOURCE_REF         ref COMPLÈTE du workflow : `refs/tags/vX.Y.Z` en release (c'est seulement
      //                                  alors qu'un tag existe), `refs/heads/...` sinon (source désigné par le commit).
      // Vides ou invalides : la console n'affiche aucun lien, mais le commit exact ou un message « source non configuré ».
      source: { repository: '', commit: '', ref: '' },
    },
  },
  colorMode: {
    preference: 'system',
    fallback: 'light',
    storageKey: 'rmm-color-mode',
  },
  icon: {
    // Icônes servies depuis @iconify-json/material-symbols (aucun appel à un service tiers).
    serverBundle: { collections: ['material-symbols'] },
    provider: 'server',
    fallbackToApi: false,
  },
  fonts: {
    // Geist et Geist Mono (maquette, direction « graphite ») : fichiers woff2 du dépôt
    // (public/fonts/, licence OFL-1.1, voir NOTICE), nommés `<Famille>-<graisse>.woff2` pour le
    // fournisseur `local`. Aucun fournisseur distant : `provider: 'local'` au niveau global retire
    // google, bunny, fontshare… avant leur initialisation, la construction ne sort pas sur le réseau
    // (tests/unit/offline-build.spec.ts ; `RUN --network=none` dans build/console/Dockerfile).
    provider: 'local',
    families: [
      { name: 'Geist', provider: 'local', weights: [400, 500, 600], styles: ['normal'], subsets: ['latin'] },
      { name: 'Geist Mono', provider: 'local', weights: [400, 500], styles: ['normal'], subsets: ['latin'] },
    ],
  },
  i18n: {
    defaultLocale: 'fr',
    strategy: 'no_prefix',
    locales: [
      { code: 'fr', language: 'fr-FR', name: 'Français', file: 'fr.json' },
      { code: 'en', language: 'en-US', name: 'English', file: 'en.json' },
    ],
    detectBrowserLanguage: {
      useCookie: true,
      cookieKey: 'rmm_locale',
      fallbackLocale: 'fr',
      redirectOn: 'root',
    },
  },
  // Toutes les réponses (pages, API de Nitro, fichiers) : écrans de connexion et de consentement compris.
  routeRules: {
    '/**': { headers: SECURITY_HEADERS },
  },
  typescript: {
    strict: true,
  },
})
