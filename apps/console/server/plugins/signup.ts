// Entretien de l'inscription libre (ADR 0035 § 5, server/lib/signup/service.ts), en mode hébergé seulement : au
// démarrage (après deux minutes, le temps que rmm-server ait migré), puis toutes les heures. Chaque étape est
// idempotente ; un échec est journalisé et repris au passage suivant. Coupé avec les purges
// (`RMM_CONSOLE_RETENTION=off`, tests) et en mode test de la conservation, qui n'écrit rien.
import { loadHostingMode } from '../lib/config'
import { loadRetentionConfig } from '../lib/conservation'
import { loadSignupMode } from '../lib/signup/config'
import { runSignupMaintenance } from '../lib/signup/service'
import { serverAudit, serverConfig, serverDataPool, serverPool } from '../utils/auth'

const FIRST_RUN_MS = 2 * 60_000
const PERIOD_MS = 60 * 60 * 1000

export default defineNitroPlugin(() => {
  if (import.meta.prerender) return
  if (loadHostingMode() !== 'hosted' && loadSignupMode() === 'invitation') return
  // Lue dès le démarrage : une inscription libre mal configurée arrête la console, pas la première requête.
  serverConfig()
  if (process.env.RMM_CONSOLE_RETENTION?.trim() === 'off' || loadRetentionConfig().dryRun) return
  const pass = async () => {
    try {
      const report = await runSignupMaintenance({ pool: serverPool(), dataPool: serverDataPool(), audit: serverAudit() })
      if (Object.values(report).some((n) => n > 0)) console.info(JSON.stringify({ signup: report }))
    } catch (error) {
      console.error('[inscription] entretien en échec : repris dans une heure', error)
    }
  }
  setTimeout(() => {
    void pass()
    setInterval(() => void pass(), PERIOD_MS).unref()
  }, FIRST_RUN_MS).unref()
})
