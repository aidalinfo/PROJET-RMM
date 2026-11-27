// Appels à l'API Rust de la plateforme (CDC C.4) : jeton du plugin jwt (/api/auth/token) mis en cache
// jusqu'à expiration et envoyé en `Authorization: Bearer`. Base configurable
// (NUXT_PUBLIC_RMM_API_BASE) ; vide = même origine, le proxy inverse route /api/v1 vers le Rust.

import { createTokenCache } from '~/utils/token-cache'

const tokenCache = createTokenCache(async () => {
  const res = await $fetch<{ token: string }>('/api/auth/token', { credentials: 'include' })
  return res.token
})

/** À appeler quand l'organisation active change ou à la déconnexion : le jeton porte l'organisation. */
export function resetRmmApiToken(): void {
  tokenCache.invalidate()
}

/** Jeton courant (client typé `@rmm/api-client`, plugins/rmm-client.ts). */
export const getRmmApiToken = (): Promise<string> => tokenCache.get()

export function useRmmApi() {
  const base = String(useRuntimeConfig().public.rmmApiBase ?? '').replace(/\/+$/, '')
  return $fetch.create({
    baseURL: `${base}/api/v1`,
    retry: 1,
    retryStatusCodes: [401],
    async onRequest({ options }) {
      const token = await tokenCache.get()
      const headers = new Headers(options.headers as HeadersInit | undefined)
      headers.set('Authorization', `Bearer ${token}`)
      options.headers = headers
    },
    onResponseError({ response }) {
      // Jeton refusé (expiré, révoqué, organisation changée) : le suivant sera redemandé.
      if (response.status === 401) tokenCache.invalidate()
    },
  })
}
