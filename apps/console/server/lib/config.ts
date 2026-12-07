// Configuration du serveur de la console, lue dans l'environnement. Module sans dépendance à Nuxt :
// il sert aussi aux scripts (migration, amorçage) et aux tests.

export class ConfigError extends Error {
  override name = 'ConfigError'
}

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

/** Facturation SaaS : présente seulement si Stripe est configuré (O3, O6 : rien par défaut). */
export interface BillingConfig {
  stripeSecretKey: string
  stripeWebhookSecret: string
  plans: BillingPlan[]
}

export interface ConsoleConfig {
  databaseUrl: string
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
  production: boolean
}

type Env = Record<string, string | undefined>

function required(env: Env, name: string): string {
  const value = env[name]?.trim()
  if (!value) throw new ConfigError(`variable d'environnement ${name} manquante`)
  return value
}

/** Lit la configuration ; lève `ConfigError` si une valeur obligatoire manque ou est invalide. */
export function loadConfig(env: Env = process.env): ConsoleConfig {
  const baseUrl = required(env, 'BETTER_AUTH_URL').replace(/\/+$/, '')
  try {
    new URL(baseUrl)
  } catch {
    throw new ConfigError('BETTER_AUTH_URL doit être une URL absolue')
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
    baseUrl,
    secret,
    jwtIssuer: env.RMM_JWT_ISSUER?.trim() || baseUrl,
    jwtAudience: env.RMM_JWT_AUDIENCE?.trim() || 'rmm-server',
    mcpResource: mcpResourceUrl(baseUrl),
    mcpRedirectOrigins: parseMcpRedirectOrigins(env.RMM_MCP_REDIRECT_ORIGINS),
    mcpEnabled: !!env.RMM_MCP_RESOURCE?.trim(),
    mailFrom: env.SMTP_FROM?.trim() || `RMM <no-reply@${new URL(baseUrl).hostname}>`,
    smtp,
    billing: loadBillingConfig(env),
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

/** Variables de la facturation : toutes présentes, ou aucune. */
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
 * Facturation SaaS (lot 12) : `null` sans aucune variable Stripe — l'auto-hébergement fonctionne alors
 * complètement, sans route ni écran de facturation. Une configuration partielle est une erreur : une
 * clé sans secret de webhook ne doit pas désactiver la facturation en silence.
 */
export function loadBillingConfig(env: Env = process.env): BillingConfig | null {
  const present = BILLING_ENV.filter((name) => env[name]?.trim())
  if (present.length === 0) return null
  const missing = BILLING_ENV.filter((name) => !env[name]?.trim())
  if (missing.length) throw new ConfigError(`facturation partiellement configurée : ${missing.join(', ')} manquante(s)`)
  return {
    stripeSecretKey: (env.STRIPE_SECRET_KEY as string).trim(),
    stripeWebhookSecret: (env.STRIPE_WEBHOOK_SECRET as string).trim(),
    plans: parseBillingPlans(env.RMM_BILLING_PLANS as string),
  }
}
