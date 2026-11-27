// Publication d'un binaire d'agent (utils/agent-updates.ts), fournie par le greffon
// `plugins/rmm-client.ts`. `null` hors de l'application (l'écran affiche alors une erreur d'envoi).
import { inject } from 'vue'

import { RELEASE_PUBLISHER_KEY, type ReleasePublisher } from '~/utils/agent-updates'

export function useReleasePublisher(): ReleasePublisher | null {
  return inject(RELEASE_PUBLISHER_KEY, null)
}
