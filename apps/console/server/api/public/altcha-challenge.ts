// Défi de preuve de travail ALTCHA des formulaires du site (issue #205, server/lib/altcha.ts) : appelé par le
// widget du site (CORS : origines de RMM_LEAD_ALLOWED_ORIGINS). Exempté de la liste d'IP comme /api/public/lead.
import { defineEventHandler, getRequestHeader, setResponseHeaders, setResponseStatus } from 'h3'

import { ALTCHA_CHALLENGE_GLOBAL_LIMIT, ALTCHA_CHALLENGE_RATE_LIMIT, handleAltchaChallenge } from '../../lib/altcha'
import { CLIENT_IP_HEADER } from '../../lib/ip-filter-handler'
import { createRateLimiter } from '../../lib/rate-limit'
import { leadConfig } from '../../utils/lead-runtime'

const limiter = createRateLimiter(ALTCHA_CHALLENGE_RATE_LIMIT.max, ALTCHA_CHALLENGE_RATE_LIMIT.windowMs)
const globalLimiter = createRateLimiter(ALTCHA_CHALLENGE_GLOBAL_LIMIT.max, ALTCHA_CHALLENGE_GLOBAL_LIMIT.windowMs)

export default defineEventHandler((event) => {
  const res = handleAltchaChallenge(
    { method: event.method, origin: getRequestHeader(event, 'origin') ?? null, ip: getRequestHeader(event, CLIENT_IP_HEADER) ?? null },
    { config: leadConfig(), limiter, globalLimiter },
  )
  setResponseStatus(event, res.status)
  setResponseHeaders(event, res.headers)
  return res.body
})
