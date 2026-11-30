// Téléchargement d'un installeur de l'agent (utils/agent-download.ts), fourni par le greffon
// `plugins/rmm-client.ts`. `null` hors de l'application (l'écran affiche alors une erreur).
import { inject } from 'vue'

import { RELEASE_DOWNLOADER_KEY, type ReleaseDownloader } from '~/utils/agent-download'

export function useReleaseDownloader(): ReleaseDownloader | null {
  return inject(RELEASE_DOWNLOADER_KEY, null)
}
