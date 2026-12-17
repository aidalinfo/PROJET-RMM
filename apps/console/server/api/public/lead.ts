// Point d'entrée public des formulaires du site (essai, prix fondateur, contact, nouvelles), relié à Brevo
// (issue #205, server/lib/lead.ts). Sans authentification : exempté de la liste d'IP (00.ip-filter.ts,
// Caddyfile), protégé par l'origine, la preuve de travail ALTCHA (altcha.ts), le champ piège, la limite de débit et la validation stricte.
import { defineEventHandler, getRequestHeader, readRawBody, setResponseHeaders, setResponseStatus } from 'h3'

import { CLIENT_IP_HEADER } from '../../lib/ip-filter-handler'
import { createRateLimiter, handleLead, LEAD_MAX_BODY_BYTES, LEAD_RATE_LIMIT } from '../../lib/lead'
import { leadConfig, verifyAltcha } from '../../utils/lead-runtime'

const limiter = createRateLimiter(LEAD_RATE_LIMIT.max, LEAD_RATE_LIMIT.windowMs)
export default defineEventHandler(async (event) => {
  const declared = Number(getRequestHeader(event, 'content-length') ?? 0)
  const raw = event.method === 'POST' && declared <= LEAD_MAX_BODY_BYTES ? ((await readRawBody(event, 'utf8')) ?? null) : null
  const res = await handleLead(
    {
      method: event.method,
      origin: getRequestHeader(event, 'origin') ?? null,
      contentType: getRequestHeader(event, 'content-type') ?? null,
      ip: getRequestHeader(event, CLIENT_IP_HEADER) ?? null,
      body: raw,
    },
    {
      config: leadConfig(),
      limiter,
      verifyAltcha,
      fetch: (url, init) => fetch(url, init),
      log: (entry) => console.info(JSON.stringify({ lead: entry })),
    },
  )
  setResponseStatus(event, res.status)
  setResponseHeaders(event, res.headers)
  return res.body
})
