// Point d'entrée public des formulaires du site (essai, prix fondateur, contact, nouvelles), relié à Brevo
// (issue #205, server/lib/lead.ts). Sans authentification : exempté de la liste d'IP (00.ip-filter.ts,
// Caddyfile), protégé par l'origine, la preuve de travail ALTCHA (altcha.ts), le champ piège, la limite de débit et la validation stricte.
//
// Le corps n'est lu qu'après les contrôles qui n'en ont pas besoin, et jamais au-delà de
// `LEAD_MAX_BODY_BYTES`, avec ou sans `Content-Length` (issue #296) ; au dépassement, connexion fermée.
import { defineEventHandler, getRequestHeader, setResponseHeader, setResponseHeaders, setResponseStatus } from 'h3'

import { readEventBodyWithin } from '../../lib/body-limit'
import { CLIENT_IP_HEADER } from '../../lib/ip-filter-handler'
import { createRateLimiter, handleLead, LEAD_GLOBAL_LIMIT, LEAD_MAX_BODY_BYTES, LEAD_RATE_LIMIT } from '../../lib/lead'
import { leadConfig, verifyAltcha } from '../../utils/lead-runtime'

const limiter = createRateLimiter(LEAD_RATE_LIMIT.max, LEAD_RATE_LIMIT.windowMs)
const globalLimiter = createRateLimiter(LEAD_GLOBAL_LIMIT.max, LEAD_GLOBAL_LIMIT.windowMs)

export default defineEventHandler(async (event) => {
  let overflow = false
  const res = await handleLead(
    {
      method: event.method,
      origin: getRequestHeader(event, 'origin') ?? null,
      contentType: getRequestHeader(event, 'content-type') ?? null,
      ip: getRequestHeader(event, CLIENT_IP_HEADER) ?? null,
      readBody: async () => {
        const read = await readEventBodyWithin(event, LEAD_MAX_BODY_BYTES)
        if (!read.ok) {
          overflow = true
          return null
        }
        return read.body.length ? read.body.toString('utf8') : null
      },
    },
    {
      config: leadConfig(),
      limiter,
      globalLimiter,
      verifyAltcha,
      fetch: (url, init) => fetch(url, init),
      log: (entry) => console.info(JSON.stringify({ lead: entry })),
    },
  )
  setResponseStatus(event, res.status)
  setResponseHeaders(event, res.headers)
  // Reste du corps jamais lu : la connexion ne sert pas d'autre requête.
  if (overflow) setResponseHeader(event, 'connection', 'close')
  return res.body
})
