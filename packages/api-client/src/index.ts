// Client typé de l'API de la console (`/api/v1`), généré depuis le contrat OpenAPI produit par le Rust
// (CDC §4.7.1). Les types viennent de `schema.ts` ; ne rien écrire à la main ici qui doublonne le
// contrat.

import createClient, { type Client, type Middleware } from 'openapi-fetch'
import type { components, operations, paths } from './schema'

export type { components, operations, paths }

/** Schémas du contrat (`Schemas['MachineDto']`, `Schemas['ErrorBody']`…). */
export type Schemas = components['schemas']

/** Client typé : `client.GET('/machines', { params: { query: { status: 'online' } } })`. */
export type RmmApiClient = Client<paths>

export interface RmmApiClientOptions {
  /** Base de l'API, ex. `https://console.exemple.fr/api/v1` (ou `/api/v1` en même origine). */
  baseUrl: string
  /** Jeton Better Auth (`/api/auth/token`), envoyé en `Authorization: Bearer`. */
  getToken: () => string | Promise<string>
  /** Appelé sur une réponse 401 (jeton expiré ou organisation changée) : invalider le cache. */
  onUnauthorized?: () => void
  fetch?: (request: Request) => Promise<Response>
}

export function createRmmApiClient(options: RmmApiClientOptions): RmmApiClient {
  const client = createClient<paths>({ baseUrl: options.baseUrl, fetch: options.fetch })
  const auth: Middleware = {
    async onRequest({ request }) {
      request.headers.set('Authorization', `Bearer ${await options.getToken()}`)
      return request
    },
    onResponse({ response }) {
      if (response.status === 401) options.onUnauthorized?.()
      return response
    },
  }
  client.use(auth)
  return client
}
