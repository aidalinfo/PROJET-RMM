// Toutes les routes de Better Auth : /api/auth/* (connexion, organisations, /token, /jwks…).
//
// Corps borné AVANT Better Auth (issue #296) : better-call lit le corps entier avant le contrôle d'origine,
// la session et les crochets, et plusieurs de ces routes sont hors listes d'IP (webhook Stripe, OAuth du MCP).
// Au-delà de la borne (`authBodyLimit`), 413 et connexion fermée, sans lire le reste.
import { createError, defineEventHandler, getRequestURL, setResponseHeader, toWebRequest } from 'h3'

import { authBodyLimit, hasPayload, readEventBodyWithin } from '../../lib/body-limit'
import { serverAuth } from '../../utils/auth'

export default defineEventHandler(async (event) => {
  if (!hasPayload(event.method)) return serverAuth().handler(toWebRequest(event))
  const read = await readEventBodyWithin(event, authBodyLimit(event.path))
  if (!read.ok) {
    setResponseHeader(event, 'connection', 'close')
    throw createError({ statusCode: 413, statusMessage: 'Payload Too Large', data: { code: 'PAYLOAD_TOO_LARGE' } })
  }
  const request = new Request(getRequestURL(event), { method: event.method, headers: event.headers, body: new Uint8Array(read.body) })
  return serverAuth().handler(request)
})
