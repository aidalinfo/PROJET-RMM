// Client de la page publique de téléchargement (utils/download-page.ts) sur la base de l'API, et ouverture
// du lien de téléchargement : séparés pour que les tests de la page les remplacent.

import { createPublicDownloadClient, type PublicDownloadClient } from '~/utils/download-page'
import { apiBaseUrl } from '~/utils/rmm-client'

export function usePublicDownload(): { client: PublicDownloadClient; open: (url: string) => void } {
  const baseUrl = apiBaseUrl(String(useRuntimeConfig().public.rmmApiBase ?? ''), window.location.origin)
  return {
    client: createPublicDownloadClient({ baseUrl }),
    // Navigation vers le lien : le navigateur du téléphone télécharge l'APK (`Content-Disposition: attachment`).
    open: (url) => window.location.assign(url),
  }
}
