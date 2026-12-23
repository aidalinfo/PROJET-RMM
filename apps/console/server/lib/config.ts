// Configuration du serveur de la console, lue dans l'environnement. Module sans dépendance à Nuxt :
// il sert aussi aux scripts (migration, amorçage) et aux tests.
import { PRODUCT_NAME } from '../../shared/brand'
import { ConfigError } from './config-error'
import { loadSignupConfig, type SignupConfig } from './signup/config'
import { loadOnboardingConfig, type OnboardingConfig, type OnboardingUnavailable } from './onboarding/config'

export { ConfigError }

export interface SmtpConfig {
  host: string
  port: number
  secure: boolean
  user?: string
  password?: string
}

/**
 * Offre de l'hébergement SaaS (CDC §10.1, §11.3), déclarée par configuration : jamais en dur. Toutes
 * les fonctions du produit sont incluses dans toutes les offres (N6) : une offre ne porte qu'un prix.
 */
export interface BillingPlan {
  /** Identifiant stable de l'offre (minuscules, chiffres, tirets), enregistré avec l'abonnement. */
  name: string
  /** Libellé affiché ; à défaut, l'identifiant. */
  label?: string
  /** Prix Stripe récurrent de l'offre (`price_…`). */
  priceId: string
  /** Prix Stripe par siège : la quantité suit le nombre de membres de l'organisation. */
  seatPriceId?: string
  /** Prix Stripe annuel (facultatif, incompatible avec un prix par siège mensuel). */
  annualPriceId?: string
  /** Jours d'essai gratuit à la première souscription de l'organisation. */
  trialDays?: number
}

/** Facturation SaaS : présente en mode hébergé seulement (O3, O6 : rien par défaut). */
/** Mode du compte Stripe : clés réelles (`live`) ou de test (`test`). */
export type StripeMode = 'live' | 'test'

export interface BillingConfig {
  /** Mode déclaré (`RMM_BILLING_STRIPE_MODE`, `live` par défaut en production), vérifié sur la clé. */
  stripeMode: StripeMode
  stripeSecretKey: string
  stripeWebhookSecret: string
  plans: BillingPlan[]
}

export interface ConsoleConfig {
  /** Rôle `rmm` : schéma `auth` seulement. */
  databaseUrl: string
  /** Rôle `rmm_console_data` : schéma `rmm` seulement (`RMM_DATA_DATABASE_URL`, issue #22). */
  dataDatabaseUrl: string
  /** URL publique de la console (`BETTER_AUTH_URL`), origine des liens envoyés par courriel. */
  baseUrl: string
  secret: string
  jwtIssuer: string
  jwtAudience: string
  /** Ressource du serveur MCP (RFC 8707) : `<baseUrl>/mcp`, servie par rmm-server. */
  mcpResource: string
  /**
   * Origines HTTPS acceptées comme URL de retour à l'inscription dynamique d'un client MCP, en plus de la
   * boucle locale (`RMM_MCP_REDIRECT_ORIGINS`, séparées par des virgules).
   */
  mcpRedirectOrigins: string[]
  /**
   * Serveur MCP servi (`RMM_MCP_RESOURCE` posée, interrupteur unique de l'ADR 0018). Faux : le serveur
   * d'autorisation OAuth de la console répond 404 lui aussi (inscription, autorisation, découverte).
   */
  mcpEnabled: boolean
  mailFrom: string
  smtp: SmtpConfig | null
  billing: BillingConfig | null
  /**
   * Onboarding d'une structure (issue #253). `{ unavailable }` quand la signature n'est pas active (drapeau
   * `RMM_ESIGN_OPENAPI_ENABLED` éteint, par défaut, ou clés absentes) : routes en 404, aucun appel Openapi.
   */
  onboarding?: OnboardingConfig | OnboardingUnavailable | null
  /** Inscription libre (ADR 0035, lot L3) : `null` par défaut, un compte ne se crée que sur invitation. */
  signup: SignupConfig | null
  production: boolean
}

type Env = Record<string, string | undefined>

function required(env: Env, name: string): string {
  const value = env[name]?.trim()
  if (!value) throw new ConfigError(`variable d'environnement ${name} manquante`)
  return value
}

/** Hôte de boucle locale : `localhost`, `*.localhost`, `127.0.0.0/8`, `::1`. */
export function isLoopbackHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/^\[|\]$/g, '')
  return host === 'localhost' || host.endsWith('.localhost') || host === '::1' || /^127(?:\.\d{1,3}){3}$/.test(host)
}

/** Lit la configuration ; lève `ConfigError` si une valeur obligatoire manque ou est invalide. */
export function loadConfig(env: Env = process.env): ConsoleConfig {
  const baseUrl = required(env, 'BETTER_AUTH_URL').replace(/\/+$/, '')
  let parsedBaseUrl: URL
  try {
    parsedBaseUrl = new URL(baseUrl)
  } catch {
    throw new ConfigError('BETTER_AUTH_URL doit être une URL absolue')
  }
  // URL publique de la console : HTTPS, sauf en boucle locale (développement, aperçu). En `http://`, les
  // cookies de session perdraient `Secure` (auth.ts, `useSecureCookies`) et circuleraient en clair
  // (issue #23). Le transport interne (console → API Rust) a sa propre variable et n'est pas concerné.
  if (parsedBaseUrl.protocol !== 'https:' && !(parsedBaseUrl.protocol === 'http:' && isLoopbackHost(parsedBaseUrl.hostname))) {
    throw new ConfigError('BETTER_AUTH_URL doit être en https:// (http:// seulement pour localhost)')
  }
  const secret = required(env, 'BETTER_AUTH_SECRET')
  if (secret.length < 32) throw new ConfigError('BETTER_AUTH_SECRET doit compter au moins 32 caractères')

  let smtp: SmtpConfig | null = null
  const smtpHost = env.SMTP_HOST?.trim()
  const smtpPort = env.SMTP_PORT?.trim()
  if (smtpHost && smtpPort) {
    const port = Number(smtpPort)
    if (!Number.isInteger(port) || port < 1 || port > 65535) throw new ConfigError('SMTP_PORT invalide')
    smtp = {
      host: smtpHost,
      port,
      secure: env.SMTP_SECURE === 'true' || port === 465,
      user: env.SMTP_USER?.trim() || undefined,
      password: env.SMTP_PASSWORD || undefined,
    }
  }

  return {
    databaseUrl: required(env, 'DATABASE_URL'),
    // Absente : DATABASE_URL (développement, tests) ; voir `dataDatabaseUrl` (db.ts).
    dataDatabaseUrl: env.RMM_DATA_DATABASE_URL?.trim() || required(env, 'DATABASE_URL'),
    baseUrl,
    secret,
    jwtIssuer: env.RMM_JWT_ISSUER?.trim() || baseUrl,
    jwtAudience: env.RMM_JWT_AUDIENCE?.trim() || 'rmm-server',
    mcpResource: mcpResourceUrl(baseUrl),
    mcpRedirectOrigins: parseMcpRedirectOrigins(env.RMM_MCP_REDIRECT_ORIGINS),
    mcpEnabled: !!env.RMM_MCP_RESOURCE?.trim(),
    mailFrom: env.SMTP_FROM?.trim() || `${PRODUCT_NAME} <no-reply@${new URL(baseUrl).hostname}>`,
    smtp,
    billing: loadBillingConfig(env),
    onboarding: loadOnboardingConfig(env, { baseUrl, production: env.NODE_ENV === 'production' }),
    signup: loadSignupConfig(env, { hosted: loadHostingMode(env) === 'hosted', production: env.NODE_ENV === 'production', smtp: smtp !== null }),
    production: env.NODE_ENV === 'production',
  }
}

/** Ressource du serveur MCP pour une console servie à `baseUrl` (sans barre finale). */
export function mcpResourceUrl(baseUrl: string): string {
  return `${baseUrl.replace(/\/+$/, '')}/mcp`
}

/** Clients MCP connus par défaut : claude.ai (et son domaine claude.com), ChatGPT. */
export const DEFAULT_MCP_REDIRECT_ORIGINS = ['https://claude.ai', 'https://claude.com', 'https://chatgpt.com'] as const

/**
 * Origines de `RMM_MCP_REDIRECT_ORIGINS` (absente : `DEFAULT_MCP_REDIRECT_ORIGINS` ; vide : aucune, la
 * boucle locale seule). Chaque valeur doit être une origine HTTPS exacte (ni chemin, ni barre finale) :
 * une valeur mal écrite empêche le démarrage plutôt que d'ouvrir ou de fermer en silence.
 */
export function parseMcpRedirectOrigins(raw: string | undefined): string[] {
  if (raw === undefined) return [...DEFAULT_MCP_REDIRECT_ORIGINS]
  const values = raw.split(',').map((v) => v.trim()).filter(Boolean)
  for (const value of values) {
    let origin: string
    try {
      origin = new URL(value).origin
    } catch {
      throw new ConfigError(`RMM_MCP_REDIRECT_ORIGINS : « ${value} » n'est pas une URL`)
    }
    if (origin !== value || !value.startsWith('https://')) {
      throw new ConfigError(`RMM_MCP_REDIRECT_ORIGINS : « ${value} » doit être une origine HTTPS exacte (ex. https://claude.ai)`)
    }
  }
  return [...new Set(values)]
}

/** Variables de la facturation : toutes exigées en mode hébergé, ignorées sinon. */
export const BILLING_ENV = ['STRIPE_SECRET_KEY', 'STRIPE_WEBHOOK_SECRET', 'RMM_BILLING_PLANS'] as const

const PLAN_NAME = /^[a-z0-9][a-z0-9-]{0,31}$/
const PLAN_KEYS = new Set(['name', 'label', 'priceId', 'seatPriceId', 'annualPriceId', 'trialDays'])

function optionalString(plan: Record<string, unknown>, key: string, where: string): string | undefined {
  const value = plan[key]
  if (value === undefined) return undefined
  if (typeof value !== 'string' || !value.trim()) throw new ConfigError(`RMM_BILLING_PLANS : ${where}.${key} doit être une chaîne non vide`)
  return value.trim()
}

/** Offres déclarées dans `RMM_BILLING_PLANS` (tableau JSON). Lève `ConfigError` si une offre est invalide. */
export function parseBillingPlans(raw: string): BillingPlan[] {
  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    throw new ConfigError('RMM_BILLING_PLANS doit être un tableau JSON')
  }
  if (!Array.isArray(parsed) || parsed.length === 0) throw new ConfigError('RMM_BILLING_PLANS doit déclarer au moins une offre')
  const names = new Set<string>()
  return parsed.map((item, index) => {
    const where = `offre ${index + 1}`
    if (!item || typeof item !== 'object' || Array.isArray(item)) throw new ConfigError(`RMM_BILLING_PLANS : ${where} doit être un objet`)
    const plan = item as Record<string, unknown>
    const unknown = Object.keys(plan).filter((k) => !PLAN_KEYS.has(k))
    if (unknown.length) throw new ConfigError(`RMM_BILLING_PLANS : ${where}, champ(s) inconnu(s) ${unknown.join(', ')}`)
    const name = plan.name
    if (typeof name !== 'string' || !PLAN_NAME.test(name)) throw new ConfigError(`RMM_BILLING_PLANS : ${where}.name doit suivre ${PLAN_NAME.source}`)
    if (names.has(name)) throw new ConfigError(`RMM_BILLING_PLANS : offre « ${name} » déclarée deux fois`)
    names.add(name)
    const priceId = optionalString(plan, 'priceId', where)
    if (!priceId) throw new ConfigError(`RMM_BILLING_PLANS : ${where}.priceId manquant`)
    const seatPriceId = optionalString(plan, 'seatPriceId', where)
    const annualPriceId = optionalString(plan, 'annualPriceId', where)
    // Stripe Checkout exige le même intervalle pour toutes les lignes d'un abonnement.
    if (seatPriceId && annualPriceId) throw new ConfigError(`RMM_BILLING_PLANS : offre « ${name} », annualPriceId et seatPriceId ne se combinent pas`)
    let trialDays: number | undefined
    if (plan.trialDays !== undefined) {
      if (typeof plan.trialDays !== 'number' || !Number.isInteger(plan.trialDays) || plan.trialDays < 1 || plan.trialDays > 365) {
        throw new ConfigError(`RMM_BILLING_PLANS : offre « ${name} », trialDays doit être un entier de 1 à 365`)
      }
      trialDays = plan.trialDays
    }
    const label = optionalString(plan, 'label', where)
    return {
      name,
      priceId,
      ...(label ? { label } : {}),
      ...(seatPriceId ? { seatPriceId } : {}),
      ...(annualPriceId ? { annualPriceId } : {}),
      ...(trialDays ? { trialDays } : {}),
    }
  })
}

/**
 * Mode Stripe de l'instance, vérifié sur le préfixe de la clé (issue #27) : une clé de test en production
 * accepterait des abonnements « payés » sans encaissement, une clé réelle sur un poste de développement
 * facturerait de vrais clients. Mode déclaré par `RMM_BILLING_STRIPE_MODE` ; sans lui, `live` en
 * production (`NODE_ENV=production`, valeur de l'image) et `test` ailleurs. La préproduction, qui tourne
 * avec l'image, déclare donc `RMM_BILLING_STRIPE_MODE=test` (décision du commanditaire, 2026-12-07).
 * Le message d'erreur ne cite jamais la clé.
 */
function stripeModeOf(env: Env, key: string): StripeMode {
  const declared = env.RMM_BILLING_STRIPE_MODE?.trim()
  if (declared && declared !== 'live' && declared !== 'test') throw new ConfigError('RMM_BILLING_STRIPE_MODE doit valoir live ou test')
  const mode: StripeMode = (declared as StripeMode | undefined) || (env.NODE_ENV === 'production' ? 'live' : 'test')
  const keyMode = /^(?:sk|rk)_live_/.test(key) ? 'live' : /^(?:sk|rk)_test_/.test(key) ? 'test' : null
  if (!keyMode) throw new ConfigError('STRIPE_SECRET_KEY doit être une clé secrète ou restreinte Stripe (sk_live_, rk_live_, sk_test_ ou rk_test_)')
  if (keyMode !== mode) {
    throw new ConfigError(
      `STRIPE_SECRET_KEY est une clé de ${keyMode === 'test' ? 'test' : 'production'} alors que le mode Stripe est « ${mode} »` +
        (declared ? '' : ` (défaut ${env.NODE_ENV === 'production' ? 'en production' : 'hors production'})`) +
        ' : corriger la clé ou poser RMM_BILLING_STRIPE_MODE',
    )
  }
  return mode
}

/** Mode d'exploitation de l'instance (ADR 0035 § 7, issue #107), mêmes valeurs que rmm-server. */
export type HostingMode = 'self-hosted' | 'hosted'

/** `RMM_HOSTING_MODE`, auto-hébergé par défaut. Une valeur inconnue est une erreur, jamais le défaut. */
export function loadHostingMode(env: Env = process.env): HostingMode {
  const mode = env.RMM_HOSTING_MODE?.trim() || 'self-hosted'
  if (mode !== 'self-hosted' && mode !== 'hosted') throw new ConfigError('RMM_HOSTING_MODE doit valoir self-hosted ou hosted')
  return mode
}

/**
 * Variables Stripe posées sur une instance auto-hébergée : ignorées, mais signalées au démarrage (noms
 * seulement, jamais une valeur). Vide en mode hébergé.
 */
export function ignoredBillingVariables(env: Env = process.env): string[] {
  return loadHostingMode(env) === 'hosted' ? [] : BILLING_ENV.filter((name) => env[name]?.trim())
}

/**
 * Facturation SaaS (lot 12) : `null` en mode auto-hébergé — la console fonctionne alors complètement,
 * sans route ni écran de facturation, quelles que soient les variables Stripe. En mode hébergé, la
 * configuration est complète ou la console ne démarre pas : une clé sans secret de webhook ne doit pas
 * désactiver la facturation en silence.
 */
export function loadBillingConfig(env: Env = process.env): BillingConfig | null {
  if (loadHostingMode(env) === 'self-hosted') return null
  const missing = BILLING_ENV.filter((name) => !env[name]?.trim())
  if (missing.length) throw new ConfigError(`mode hébergé (RMM_HOSTING_MODE=hosted), facturation incomplète : ${missing.join(', ')} manquante(s)`)
  const stripeSecretKey = (env.STRIPE_SECRET_KEY as string).trim()
  const stripeMode = stripeModeOf(env, stripeSecretKey)
  return {
    stripeMode,
    stripeSecretKey,
    stripeWebhookSecret: (env.STRIPE_WEBHOOK_SECRET as string).trim(),
    plans: parseBillingPlans(env.RMM_BILLING_PLANS as string),
  }
}
