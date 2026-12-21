// Faux serveur de l'API : le vrai client généré (`createRmmApiClient`) sur un `fetch` simulé qui route
// les requêtes et les enregistre, et un flux SSE pilotable.
import { createRmmApiClient, type RmmApiClient } from '@rmm/api-client'

export const BASE = 'https://console.rmm.test/api/v1'
export const TOKEN = 'jeton-de-test'

export type Handler = (request: Request, url: URL) => Response | Promise<Response> | undefined

export function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
}

export function errorBody(status: number, code: string): Response {
  return json({ code, message: code }, status)
}

export interface FakeApi {
  client: RmmApiClient
  requests: Request[]
  /** Requêtes reçues pour un chemin (relatif à /api/v1) et une méthode. */
  calls(method: string, path: RegExp | string): Request[]
}

/** Client typé sur un faux `fetch` : chaque requête est enregistrée puis passée aux gestionnaires. */
export function fakeApi(handlers: Handler[]): FakeApi {
  const requests: Request[] = []
  const client = createRmmApiClient({
    baseUrl: BASE,
    getToken: async () => TOKEN,
    fetch: async (request) => {
      requests.push(request)
      if (request.headers.get('Authorization') !== `Bearer ${TOKEN}`) return errorBody(401, 'unauthenticated')
      const url = new URL(request.url)
      for (const handler of handlers) {
        const response = await handler(request, url)
        if (response) return response
      }
      return errorBody(404, 'not_found')
    },
  })
  const calls = (method: string, path: RegExp | string) =>
    requests.filter((r) => {
      const p = new URL(r.url).pathname.replace('/api/v1', '')
      return r.method === method && (typeof path === 'string' ? p === path : path.test(p))
    })
  return { client, requests, calls }
}

/** Gestionnaire d'une route : méthode + chemin exact ou motif (relatif à /api/v1). */
export function route(method: string, path: RegExp | string, respond: (request: Request, url: URL) => Response | Promise<Response>): Handler {
  return (request, url) => {
    const p = url.pathname.replace('/api/v1', '')
    const ok = request.method === method && (typeof path === 'string' ? p === path : path.test(p))
    return ok ? respond(request, url) : undefined
  }
}

/** `GET /me` avec les capacités données ; `roleCapabilities` : celles du rôle seul (fonctionnalité coupée, #311). */
export function me(capabilities: string[], roleCapabilities: string[] = capabilities): Handler {
  return route('GET', '/me', () =>
    json({ user_id: 'u1', email: 'tech@exemple.fr', organization_id: 'o1', role: 'technician', capabilities, role_capabilities: roleCapabilities, client_ip: '127.0.0.1' }),
  )
}

/** Flux SSE piloté par le test. */
export function sseStream() {
  const encoder = new TextEncoder()
  let controller!: ReadableStreamDefaultController<Uint8Array>
  const stream = new ReadableStream<Uint8Array>({
    start(c) {
      controller = c
    },
  })
  return {
    stream,
    response: () => new Response(stream, { headers: { 'Content-Type': 'text/event-stream' } }),
    raw(text: string) {
      controller.enqueue(encoder.encode(text))
    },
    send(event: string, data: unknown) {
      controller.enqueue(encoder.encode(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`))
    },
    close() {
      controller.close()
    },
  }
}

