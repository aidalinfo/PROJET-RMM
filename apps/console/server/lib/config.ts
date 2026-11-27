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

export interface ConsoleConfig {
  databaseUrl: string
  /** URL publique de la console (`BETTER_AUTH_URL`), origine des liens envoyés par courriel. */
  baseUrl: string
  secret: string
  jwtIssuer: string
  jwtAudience: string
  mailFrom: string
  smtp: SmtpConfig | null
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
    mailFrom: env.SMTP_FROM?.trim() || `RMM <no-reply@${new URL(baseUrl).hostname}>`,
    smtp,
    production: env.NODE_ENV === 'production',
  }
}
