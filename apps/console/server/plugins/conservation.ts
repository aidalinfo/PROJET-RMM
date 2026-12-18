// Purges de conservation de la console (issue #234, server/lib/conservation.ts) : au démarrage (après une
// minute, le temps que rmm-server ait migré), puis toutes les heures, comme le planificateur de rmm-server.
// Sessions et vérifications expirées, et organisations résiliées dont rmm-server a supprimé les données du
// parc. Une seule réplique à la fois (verrou consultatif) ; un échec est journalisé et repris au passage
// suivant. Mode test : `RMM_RETENTION_DRY_RUN=true`. Désactivable pour les tests : `RMM_CONSOLE_RETENTION=off`.
import { loadRetentionConfig, runConsoleRetention } from '../lib/conservation'
import { serverAudit, serverDataPool, serverPool } from '../utils/auth'

const FIRST_RUN_MS = 60_000
const PERIOD_MS = 60 * 60 * 1000

export default defineNitroPlugin(() => {
  if (import.meta.prerender || process.env.RMM_CONSOLE_RETENTION?.trim() === 'off') return
  const config = loadRetentionConfig()
  const pass = async () => {
    try {
      const report = await runConsoleRetention({ authPool: serverPool(), dataPool: serverDataPool(), audit: serverAudit(), config })
      if (report && (report.errors > 0 || report.organizations.length > 0)) {
        console.info(JSON.stringify({ retention: { dryRun: report.dryRun, organizations: report.organizations.length, errors: report.errors } }))
      }
    } catch (error) {
      console.error('[conservation] passage en échec : repris dans une heure', error)
    }
  }
  setTimeout(() => {
    void pass()
    setInterval(() => void pass(), PERIOD_MS).unref()
  }, FIRST_RUN_MS).unref()
})
