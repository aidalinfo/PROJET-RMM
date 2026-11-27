// Lecture d'un flux Server-Sent Events par `fetch`. `EventSource` ne sait pas envoyer
// `Authorization: Bearer` : le flux d'une exécution (`GET /executions/{id}/events`) est donc lu comme
// un corps de réponse en flux, découpé ici selon le format SSE (champs `event`, `data`, `id`, lignes
// de commentaire `:` envoyées par le maintien de connexion du serveur, fins de ligne LF, CRLF ou CR).

import type { RmmApiClient, Schemas } from '@rmm/api-client'

export interface SseMessage {
  /** Nom de l'événement (`message` s'il n'est pas donné). */
  event: string
  /** Lignes `data:` jointes par `\n`. */
  data: string
  id?: string
}

/** Position de la prochaine fin de ligne complète dans `buffer` : [index, longueur du séparateur]. */
function nextLineEnd(buffer: string, final: boolean): [number, number] | null {
  for (let i = 0; i < buffer.length; i++) {
    const ch = buffer[i]
    if (ch === '\n') return [i, 1]
    if (ch === '\r') {
      // Un CR en fin de tampon peut être suivi d'un LF dans le morceau suivant : on attend.
      if (i === buffer.length - 1 && !final) return null
      return buffer[i + 1] === '\n' ? [i, 2] : [i, 1]
    }
  }
  return null
}

/** Le flux est abandonné : un échec de son annulation n'a plus de conséquence. */
function ignoreCancelFailure(): void {
  return undefined
}

/**
 * Découpe un flux SSE en messages. Un message n'est rendu qu'à sa ligne vide finale ; un message
 * inachevé à la fermeture du flux est ignoré (comportement de la norme).
 */
export async function* parseSse(stream: ReadableStream<Uint8Array>, signal?: AbortSignal): AsyncGenerator<SseMessage> {
  const reader = stream.getReader()
  // Abandon : la lecture en cours se termine (un `fetch` réel le fait déjà en interrompant le corps).
  const onAbort = () => {
    reader.cancel().catch(ignoreCancelFailure)
  }
  signal?.addEventListener('abort', onAbort, { once: true })
  const decoder = new TextDecoder()
  let buffer = ''
  let event = ''
  let data: string[] = []
  let id: string | undefined
  let finished = false
  try {
    while (!finished) {
      const { value, done } = await reader.read()
      if (done) {
        finished = true
        buffer += decoder.decode()
      } else {
        buffer += decoder.decode(value, { stream: true })
      }
      for (let end = nextLineEnd(buffer, finished); end; end = nextLineEnd(buffer, finished)) {
        const line = buffer.slice(0, end[0])
        buffer = buffer.slice(end[0] + end[1])
        if (line === '') {
          if (data.length > 0) yield { event: event || 'message', data: data.join('\n'), id }
          event = ''
          data = []
          continue
        }
        if (line.startsWith(':')) continue
        const colon = line.indexOf(':')
        const field = colon === -1 ? line : line.slice(0, colon)
        let fieldValue = colon === -1 ? '' : line.slice(colon + 1)
        if (fieldValue.startsWith(' ')) fieldValue = fieldValue.slice(1)
        if (field === 'event') event = fieldValue
        else if (field === 'data') data.push(fieldValue)
        else if (field === 'id') id = fieldValue
      }
    }
  } finally {
    signal?.removeEventListener('abort', onAbort)
    if (!finished) reader.cancel().catch(ignoreCancelFailure)
    reader.releaseLock()
  }
}

export type ExecutionEvent = Schemas['ExecutionEventDto']

const EVENT_TYPES = new Set(['snapshot', 'output', 'finished', 'lagged', 'end'])

/** Traduit un message SSE en événement d'exécution ; `null` si le message est inconnu ou illisible. */
export function toExecutionEvent(message: SseMessage): ExecutionEvent | null {
  try {
    const parsed = JSON.parse(message.data) as { type?: unknown }
    const type = typeof parsed.type === 'string' ? parsed.type : message.event
    if (!EVENT_TYPES.has(type)) return null
    return { ...parsed, type } as ExecutionEvent
  } catch {
    // Données non JSON : message ignoré (le serveur n'en envoie pas ; le flux continue).
    return null
  }
}

export type FollowOutcome =
  | { kind: 'end' }
  | { kind: 'aborted' }
  | { kind: 'failed'; status?: number; code?: string }

export interface FollowOptions {
  signal?: AbortSignal
  /** Délais successifs avant chaque reconnexion après une coupure ; au-delà, abandon. */
  retryDelaysMs?: number[]
  /** Attente (remplaçable dans les tests). */
  sleep?: (ms: number, signal?: AbortSignal) => Promise<void>
  /** Appelé à chaque (re)connexion, avant le premier événement. */
  onConnect?: (attempt: number) => void
}

const DEFAULT_RETRY_DELAYS = [500, 1000, 2000, 4000, 8000]

function defaultSleep(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, ms)
    signal?.addEventListener(
      'abort',
      () => {
        clearTimeout(timer)
        resolve()
      },
      { once: true },
    )
  })
}

/**
 * Suit une exécution jusqu'à l'événement `end`. Le flux est rouvert s'il se ferme avant `end`
 * (coupure réseau, redémarrage du serveur) ou après `lagged` (messages perdus : le serveur renvoie un
 * `snapshot` complet à la reconnexion). Une erreur 4xx (exécution introuvable, droit refusé) arrête le
 * suivi ; un 401 est retenté une fois, le jeton ayant été invalidé entre-temps.
 */
export async function followExecution(
  client: RmmApiClient,
  executionId: string,
  onEvent: (event: ExecutionEvent) => void,
  options: FollowOptions = {},
): Promise<FollowOutcome> {
  const { signal } = options
  const delays = options.retryDelaysMs ?? DEFAULT_RETRY_DELAYS
  const sleep = options.sleep ?? defaultSleep
  let failures = 0
  let attempt = 0
  let unauthorizedRetried = false

  while (!signal?.aborted) {
    let reconnectNow = false
    try {
      options.onConnect?.(attempt++)
      const { data, error, response } = await client.GET('/executions/{id}/events', {
        params: { path: { id: executionId } },
        parseAs: 'stream',
        headers: { Accept: 'text/event-stream' },
        signal,
      })
      if (error !== undefined || !data) {
        const status = response.status
        if (status === 401 && !unauthorizedRetried) {
          unauthorizedRetried = true
          reconnectNow = true
        } else if (status >= 400 && status < 500) {
          const code = typeof (error as { code?: unknown } | undefined)?.code === 'string' ? (error as { code: string }).code : undefined
          return { kind: 'failed', status, code }
        }
      } else {
        for await (const message of parseSse(data as ReadableStream<Uint8Array>, signal)) {
          const event = toExecutionEvent(message)
          if (!event) continue
          failures = 0
          onEvent(event)
          if (signal?.aborted) return { kind: 'aborted' }
          if (event.type === 'end') return { kind: 'end' }
          if (event.type === 'lagged') {
            reconnectNow = true
            break
          }
        }
      }
    } catch (error) {
      if (signal?.aborted) return { kind: 'aborted' }
      // Coupure réseau : traitée comme une fermeture prématurée du flux, ci-dessous.
      if (!(error instanceof Error)) throw error
    }
    if (signal?.aborted) break
    if (reconnectNow) continue
    if (failures >= delays.length) return { kind: 'failed' }
    await sleep(delays[failures] ?? 0, signal)
    failures++
  }
  return { kind: 'aborted' }
}
