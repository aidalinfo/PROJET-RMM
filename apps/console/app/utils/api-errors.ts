// Erreurs de l'API Rust (`ErrorBody.code`) → clés de traduction `parc.errors.*`. Le message anglais ou
// français renvoyé par le serveur n'est jamais affiché tel quel : la console parle la langue choisie.

/** Codes stables de l'API (crates/server-api/src/error.rs). */
export const API_ERROR_CODES = ['unauthenticated', 'forbidden', 'not_found', 'invalid', 'conflict', 'internal', 'ip_not_allowed', 'machine_offline', 'machine_disabled', 'agent_timeout', 'agent_disconnected', 'feature_disabled', 'ai_session_open', 'organization_closed', 'campaign_limit', 'deployment_limit', 'auth_unavailable'] as const

export type ApiErrorCode = (typeof API_ERROR_CODES)[number]

export function apiErrorCode(error: unknown): ApiErrorCode | null {
  const code = (error as { code?: unknown } | null | undefined)?.code
  return typeof code === 'string' && (API_ERROR_CODES as readonly string[]).includes(code) ? (code as ApiErrorCode) : null
}

/** Clé de traduction d'une erreur d'appel (corps d'erreur de l'API, ou exception réseau). */
export function apiErrorKey(error: unknown): string {
  const code = apiErrorCode(error)
  return code ? `parc.errors.${code}` : 'parc.errors.generic'
}
