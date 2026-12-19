// Contrôle du source annoncé au démarrage (AGPL-3.0 § 13, server/lib/source-check.ts) : refus de démarrer en
// production sans lien vers le code source (aucune exception locale), bandeau d'avertissement ailleurs.
import { checkSource } from '../lib/source-check'

export default defineNitroPlugin(() => {
  if (import.meta.prerender) return
  const config = useRuntimeConfig()
  const result = checkSource(config.public.source as { repository?: string; commit?: string; ref?: string } | undefined, {
    nodeEnv: process.env.NODE_ENV,
  })
  if (result.verdict === 'ok') return
  for (const line of result.lines) console.error(line)
  if (result.verdict === 'refuse') process.exit(1)
})
