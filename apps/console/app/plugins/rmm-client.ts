// Fournit le client typé de l'API Rust à toute l'application (voir utils/rmm-client.ts). Le jeton vient
// du même cache que `useRmmApi` (couture Better Auth ↔ services Rust, CDC §4.6.2).
import { createRmmApiClient } from '@rmm/api-client'

import { getRmmApiToken, resetRmmApiToken } from '~/composables/useRmmApi'
import { createPackageUploader, PACKAGE_UPLOADER_KEY } from '~/utils/package-upload'
import { apiBaseUrl, RMM_CLIENT_KEY } from '~/utils/rmm-client'

export default defineNuxtPlugin((nuxtApp) => {
  const configured = String(useRuntimeConfig().public.rmmApiBase ?? '')
  const baseUrl = apiBaseUrl(configured, window.location.origin)
  const client = createRmmApiClient({ baseUrl, getToken: getRmmApiToken, onUnauthorized: resetRmmApiToken })
  nuxtApp.vueApp.provide(RMM_CLIENT_KEY, client)
  // Dépôt d'un fichier de paquet en flux brut, avec progression (utils/package-upload.ts).
  nuxtApp.vueApp.provide(PACKAGE_UPLOADER_KEY, createPackageUploader({ baseUrl, getToken: getRmmApiToken, onUnauthorized: resetRmmApiToken }))
})
