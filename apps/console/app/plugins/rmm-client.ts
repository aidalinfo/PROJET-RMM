// Fournit le client typé de l'API Rust à toute l'application (voir utils/rmm-client.ts). Le jeton vient
// du même cache que `useRmmApi` (couture Better Auth ↔ services Rust, CDC §4.6.2).
import { createRmmApiClient } from '@rmm/api-client'

import { getRmmApiToken, resetRmmApiToken } from '~/composables/useRmmApi'
import { apiBaseUrl, RMM_CLIENT_KEY } from '~/utils/rmm-client'

export default defineNuxtPlugin((nuxtApp) => {
  const configured = String(useRuntimeConfig().public.rmmApiBase ?? '')
  const client = createRmmApiClient({
    baseUrl: apiBaseUrl(configured, window.location.origin),
    getToken: getRmmApiToken,
    onUnauthorized: resetRmmApiToken,
  })
  nuxtApp.vueApp.provide(RMM_CLIENT_KEY, client)
})
