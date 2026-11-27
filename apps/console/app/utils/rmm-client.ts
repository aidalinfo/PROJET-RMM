// Client typé de l'API Rust (`@rmm/api-client`, généré depuis le contrat OpenAPI), fourni à l'application
// par le greffon `plugins/rmm-client.ts` et injecté dans les composants. Les tests fournissent le leur,
// construit sur un faux `fetch`.

import type { RmmApiClient, Schemas } from '@rmm/api-client'
import { inject, type InjectionKey } from 'vue'

export const RMM_CLIENT_KEY: InjectionKey<RmmApiClient> = Symbol('rmm-api-client')

export function useRmmClient(): RmmApiClient {
  const client = inject(RMM_CLIENT_KEY, null)
  if (!client) throw new Error('client de l\'API non fourni (plugins/rmm-client.ts)')
  return client
}

/** Base `…/api/v1` à partir de la base configurée (vide = même origine). */
export function apiBaseUrl(configured: string, origin: string): string {
  const base = configured.trim().replace(/\/+$/, '')
  return `${new URL(base || '/', origin).href.replace(/\/+$/, '')}/api/v1`
}

/** Code stable d'une réponse d'erreur (`ErrorBody.code`), s'il y en a un. */
export function errorCode(error: unknown): string | undefined {
  const code = (error as Partial<Schemas['ErrorBody']> | null | undefined)?.code
  return typeof code === 'string' ? code : undefined
}
