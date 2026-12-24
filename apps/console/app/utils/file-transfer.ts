// Transfert de fichiers (lot 6 ; docs/adr/0008-transfert-de-fichiers.md), sans Vue : testable avec un
// faux WebSocket et un faux client.
//
// Un transfert = une session du relais : `POST /machines/{id}/file-transfers` ouvre la session et rend
// le jeton du spectateur ; le navigateur ouvre la jambe (même chaîne que le terminal : sous-protocole
// `rmm.bearer.<jwt>`, puis `RelayHello`), attend `ready` (décalage de reprise et taille), puis :
// - envoi : lit le fichier par morceaux à partir du décalage et les envoie (trames 0), en respectant
//   la file du WebSocket ; l'agent vérifie l'empreinte et met le fichier en place, puis `done` ;
// - récupération : reçoit les morceaux (trames 0), puis `done` porte l'empreinte du fichier entier,
//   comparée à celle des octets assemblés.
// Une coupure se **reprend** sous le même `transfer_id` (nouvelle session), quelques fois au plus.
// L'empreinte d'un envoi est calculée avant (le serveur et l'agent la demandent d'emblée).
import type { RmmApiClient, Schemas } from '@rmm/api-client'

import { encodeData, FRAME_CLOSE, FRAME_CONTROL, FRAME_DATA } from '~/utils/relay-frames'
import { Sha256 } from '~/utils/sha256'
import { browserWebSocket, viewerHello, viewerSocketUrl, viewerSubprotocols, type ViewerAccess, type WebSocketFactory, type WebSocketLike } from '~/utils/terminal-session'
import { startRenewal, type LegRenewal } from '~/utils/viewer-renewal'

export type FileEntry = Schemas['FileEntryDto']
export type FilesResult = Schemas['FilesResultDto']

/** Taille des morceaux envoyés par la console. */
export const UPLOAD_CHUNK = 256 * 1024
/** Au-delà de ce volume en attente dans le WebSocket, l'envoi attend. */
export const HIGH_WATER = 4 * 1024 * 1024
/** Tentatives d'un transfert (la première, puis les reprises après coupure). */
export const MAX_ATTEMPTS = 4
/** Taille des lectures pour le calcul de l'empreinte avant envoi. */
const HASH_CHUNK = 4 * 1024 * 1024

/** Messages de contrôle d'un transfert (`FilesControl`, sérialisé avec `type` en snake_case). */
export type FilesControl =
  | { type: 'ready'; offset: number; size: number }
  | { type: 'done'; path: string; digest: { size: number; sha256: string } }
  | { type: 'failed'; error: { code: string; message: string; canonical?: string | null } }

/** Causes d'échec traduites (`files.errors.<clé>`) : celles de l'agent, puis celles de la console. */
export const FILES_ERROR_KEYS = [
  'invalid_path',
  'not_found',
  'access_denied',
  'redirected',
  'is_link',
  'already_exists',
  'not_a_file',
  'not_a_directory',
  'not_empty',
  'too_large',
  'busy',
  'integrity',
  'changed',
  'cancelled',
  // Fin par l'utilisateur du poste : définitive, jamais reprise (#288).
  'cancelled_by_user',
  'unsupported',
  'protocol',
  'io',
  'other',
  'offline',
  'disabled',
  'forbidden',
  'machine_not_found',
  'relay_busy',
  'interrupted',
  'ai_session_open',
  'generic',
] as const
export type FilesErrorKey = (typeof FILES_ERROR_KEYS)[number]

const KNOWN = new Set<string>(FILES_ERROR_KEYS)

/** Code d'erreur de l'agent → clé de traduction (un code inconnu devient `other`). */
export function agentErrorKey(code: string | undefined): FilesErrorKey {
  return code && KNOWN.has(code) ? (code as FilesErrorKey) : 'other'
}

/** Réponse d'erreur de l'API du transfert → clé `files.errors.*` (nom distinct de `apiErrorKey` d'api-errors.ts : auto-imports). */
export function filesErrorKey(status: number | undefined, code: string | undefined): FilesErrorKey {
  if (code === 'machine_disabled') return 'disabled'
  // Session de dépannage d'un agent IA ouverte pour la personne (409, issue #49).
  if (code === 'ai_session_open') return 'ai_session_open'
  if (code === 'machine_offline' || status === 409) return 'offline'
  if (code === 'invalid_path') return 'invalid_path'
  if (code === 'too_large' || status === 413) return 'too_large'
  if (status === 403) return 'forbidden'
  if (status === 404) return 'machine_not_found'
  if (code === 'relay_busy' || status === 503) return 'relay_busy'
  if (code === 'agent_timeout' || code === 'agent_disconnected') return 'offline'
  return 'generic'
}

const decoder = new TextDecoder()

/** Lit un contrôle de l'agent ; `null` pour un contrôle illisible ou inconnu. */
export function parseFilesControl(payload: Uint8Array): FilesControl | null {
  let value: unknown
  try {
    value = JSON.parse(decoder.decode(payload))
  } catch {
    return null
  }
  if (typeof value !== 'object' || value === null) return null
  const v = value as Record<string, unknown>
  if (v.type === 'ready' && typeof v.offset === 'number' && typeof v.size === 'number') return { type: 'ready', offset: v.offset, size: v.size }
  if (v.type === 'done' && typeof v.path === 'string' && typeof v.digest === 'object' && v.digest !== null) {
    const d = v.digest as Record<string, unknown>
    if (typeof d.size === 'number' && typeof d.sha256 === 'string') return { type: 'done', path: v.path, digest: { size: d.size, sha256: d.sha256 } }
  }
  if (v.type === 'failed' && typeof v.error === 'object' && v.error !== null) {
    const e = v.error as Record<string, unknown>
    if (typeof e.code === 'string') {
      return { type: 'failed', error: { code: e.code, message: typeof e.message === 'string' ? e.message : '', canonical: typeof e.canonical === 'string' ? e.canonical : null } }
    }
  }
  return null
}

/** Trame d'abandon envoyée par la console (le fichier temporaire du poste est supprimé). */
export function encodeAbort(): Uint8Array {
  const payload = new TextEncoder().encode('{"type":"abort"}')
  const out = new Uint8Array(payload.length + 1)
  out[0] = FRAME_CONTROL
  out.set(payload, 1)
  return out
}

/** WebSocket du transfert : celui du terminal, plus la file d'envoi. */
export interface TransferSocket extends WebSocketLike {
  readonly bufferedAmount?: number
}

export type LegOutcome =
  | { kind: 'done'; path: string; digest: { size: number; sha256: string } }
  | { kind: 'failed'; key: FilesErrorKey; canonical: string | null }
  /** Coupure : la jambe s'est fermée avant `done` ou `failed`. */
  | { kind: 'interrupted'; transferred: number }

export interface LegOptions {
  apiBase: string
  viewer: ViewerAccess
  jwt: string
  /** Jeton à jour, renvoyé sur la jambe à chaque renouvellement (#99, utils/viewer-renewal.ts). */
  getToken?: () => Promise<string>
  createSocket?: WebSocketFactory
  /** Envoi : le fichier à envoyer. */
  source?: Blob
  /** Récupération : chaque morceau reçu. */
  onData?: (bytes: Uint8Array) => void
  /** Octets transférés depuis le début du fichier, et taille totale. */
  onProgress?: (transferred: number, size: number) => void
  signal?: AbortSignal
  sleep?: (ms: number) => Promise<void>
}

const OPEN = 1
const defaultSleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms))

/** Fait vivre une jambe de transfert jusqu'à son issue. */
export function runLeg(options: LegOptions): Promise<LegOutcome> {
  return new Promise<LegOutcome>((resolve) => {
    const create = options.createSocket ?? browserWebSocket
    const sleep = options.sleep ?? defaultSleep
    const socket = create(viewerSocketUrl(options.apiBase, options.viewer.path), viewerSubprotocols(options.viewer, options.jwt)) as TransferSocket
    socket.binaryType = 'arraybuffer'
    let ended = false
    let transferred = 0
    let size = 0
    let renewal: LegRenewal | null = null

    const finish = (outcome: LegOutcome) => {
      if (ended) return
      ended = true
      renewal?.stop()
      options.signal?.removeEventListener('abort', abort)
      if (socket.readyState === OPEN || socket.readyState === 0) socket.close(1000)
      resolve(outcome)
    }
    const abort = () => {
      if (socket.readyState === OPEN) socket.send(encodeAbort())
      finish({ kind: 'failed', key: 'cancelled', canonical: null })
    }
    if (options.signal?.aborted) {
      abort()
      return
    }
    options.signal?.addEventListener('abort', abort)

    const pump = async (offset: number) => {
      const source = options.source
      if (!source) return
      let position = offset
      while (!ended && position < source.size) {
        while (!ended && (socket.bufferedAmount ?? 0) > HIGH_WATER) await sleep(10)
        if (ended || socket.readyState !== OPEN) return
        const end = Math.min(position + UPLOAD_CHUNK, source.size)
        const chunk = new Uint8Array(await source.slice(position, end).arrayBuffer())
        if (ended || socket.readyState !== OPEN) return
        socket.send(encodeData(chunk))
        position = end
        transferred = position
        options.onProgress?.(transferred, size)
      }
    }

    socket.onopen = () => {
      socket.send(viewerHello(options.viewer))
      // Un long transfert dépasse la durée de vie du jeton : la jambe est renouvelée (#99).
      if (options.getToken && !ended) renewal = startRenewal({ socket, getToken: options.getToken, initialToken: options.jwt })
    }
    socket.onmessage = (event) => {
      if (ended) return
      const data = event.data
      if (!(data instanceof ArrayBuffer) && !ArrayBuffer.isView(data)) return
      const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
      const payload = bytes.subarray(1)
      switch (bytes[0]) {
        case FRAME_DATA:
          if (!options.onData) return finish({ kind: 'failed', key: 'protocol', canonical: null })
          options.onData(payload)
          transferred += payload.length
          options.onProgress?.(transferred, size)
          return
        case FRAME_CONTROL: {
          const control = parseFilesControl(payload)
          if (control?.type === 'ready') {
            size = control.size
            transferred = control.offset
            options.onProgress?.(transferred, size)
            void pump(control.offset).catch(() => finish({ kind: 'failed', key: 'generic', canonical: null }))
          } else if (control?.type === 'done') {
            finish({ kind: 'done', path: control.path, digest: control.digest })
          } else if (control?.type === 'failed') {
            finish({ kind: 'failed', key: agentErrorKey(control.error.code), canonical: control.error.canonical ?? null })
          }
          return
        }
        case FRAME_CLOSE:
          return finish({ kind: 'interrupted', transferred })
        default:
          return finish({ kind: 'failed', key: 'protocol', canonical: null })
      }
    }
    socket.onclose = () => finish({ kind: 'interrupted', transferred })
    socket.onerror = () => {
      // L'événement `close` suit toujours.
    }
  })
}

/** Empreinte SHA-256 d'un fichier, lu par morceaux. */
export async function hashBlob(blob: Blob, onProgress?: (done: number, size: number) => void, signal?: AbortSignal): Promise<string> {
  const hasher = new Sha256()
  for (let position = 0; position < blob.size; position += HASH_CHUNK) {
    if (signal?.aborted) throw new DOMException('abandon', 'AbortError')
    hasher.update(new Uint8Array(await blob.slice(position, position + HASH_CHUNK).arrayBuffer()))
    onProgress?.(Math.min(position + HASH_CHUNK, blob.size), blob.size)
  }
  return hasher.hex()
}

export interface TransferDeps {
  client: RmmApiClient
  apiBase: string
  getToken: () => Promise<string>
  createSocket?: WebSocketFactory
  sleep?: (ms: number) => Promise<void>
  newTransferId?: () => string
}

export type TransferPhase = 'hashing' | 'transferring' | 'verifying'

export interface TransferProgress {
  phase: TransferPhase
  transferred: number
  size: number
  attempt: number
}

export type TransferResult = { ok: true; path: string; sha256: string } | { ok: false; key: FilesErrorKey; canonical: string | null }

export type DownloadResult = { ok: true; blob: Blob; sha256: string } | { ok: false; key: FilesErrorKey; canonical: string | null }

function errorCodeOf(error: unknown): string | undefined {
  const code = (error as { code?: unknown } | null | undefined)?.code
  return typeof code === 'string' ? code : undefined
}

function newId(): string {
  return crypto.randomUUID()
}

/** Ouvre (ou reprend) un transfert par l'API. */
async function open(deps: TransferDeps, machineId: string, body: Schemas['NewFileTransferDto']) {
  const { data, error, response } = await deps.client.POST('/machines/{id}/file-transfers', { params: { path: { id: machineId } }, body })
  if (!data) return { ok: false as const, key: filesErrorKey(response?.status, errorCodeOf(error)) }
  return { ok: true as const, session: data }
}

/** Envoie un fichier vers `path` sur le poste, avec reprise après coupure. */
export async function uploadFile(
  deps: TransferDeps,
  request: { machineId: string; path: string; file: Blob; overwrite: boolean; onProgress?: (progress: TransferProgress) => void; signal?: AbortSignal },
): Promise<TransferResult> {
  const size = request.file.size
  let sha256: string
  try {
    sha256 = await hashBlob(request.file, (done) => request.onProgress?.({ phase: 'hashing', transferred: done, size, attempt: 0 }), request.signal)
  } catch {
    return { ok: false, key: request.signal?.aborted ? 'cancelled' : 'generic', canonical: null }
  }
  const transferId = (deps.newTransferId ?? newId)()
  for (let attempt = 1; attempt <= MAX_ATTEMPTS; attempt++) {
    const opened = await open(deps, request.machineId, {
      direction: 'to_agent',
      path: request.path,
      size,
      sha256,
      overwrite: request.overwrite,
      transfer_id: transferId,
      // Reprise : l'agent reprend au plus à ce qu'il a gardé et l'annonce dans `ready`.
      resume_from: attempt === 1 ? 0 : size,
    })
    if (!opened.ok) return { ok: false, key: opened.key, canonical: null }
    const outcome = await runLeg({
      apiBase: deps.apiBase,
      viewer: opened.session.viewer,
      jwt: await deps.getToken(),
      getToken: deps.getToken,
      createSocket: deps.createSocket,
      source: request.file,
      sleep: deps.sleep,
      signal: request.signal,
      onProgress: (transferred) => request.onProgress?.({ phase: transferred >= size ? 'verifying' : 'transferring', transferred, size, attempt }),
    })
    if (outcome.kind === 'done') return { ok: true, path: outcome.path, sha256: outcome.digest.sha256 }
    if (outcome.kind === 'failed') return { ok: false, key: outcome.key, canonical: outcome.canonical }
    if (request.signal?.aborted) return { ok: false, key: 'cancelled', canonical: null }
    await (deps.sleep ?? defaultSleep)(500 * attempt)
  }
  return { ok: false, key: 'interrupted', canonical: null }
}

/** Récupère le fichier `path` du poste, avec reprise après coupure et contrôle d'empreinte. */
export async function downloadFile(
  deps: TransferDeps,
  request: { machineId: string; path: string; onProgress?: (progress: TransferProgress) => void; signal?: AbortSignal },
): Promise<DownloadResult> {
  const parts: Uint8Array[] = []
  const hasher = new Sha256()
  let received = 0
  const transferId = (deps.newTransferId ?? newId)()
  for (let attempt = 1; attempt <= MAX_ATTEMPTS; attempt++) {
    const opened = await open(deps, request.machineId, {
      direction: 'from_agent',
      path: request.path,
      overwrite: false,
      transfer_id: transferId,
      resume_from: received,
    })
    if (!opened.ok) return { ok: false, key: opened.key, canonical: null }
    const outcome = await runLeg({
      apiBase: deps.apiBase,
      viewer: opened.session.viewer,
      jwt: await deps.getToken(),
      getToken: deps.getToken,
      createSocket: deps.createSocket,
      sleep: deps.sleep,
      signal: request.signal,
      onData: (bytes) => {
        // Le tampon du message peut être réutilisé : copie.
        const copy = bytes.slice()
        parts.push(copy)
        hasher.update(copy)
        received += copy.length
      },
      onProgress: (transferred, size) => request.onProgress?.({ phase: 'transferring', transferred, size, attempt }),
    })
    if (outcome.kind === 'done') {
      const sha256 = hasher.hex()
      if (outcome.digest.sha256 !== sha256 || outcome.digest.size !== received) return { ok: false, key: 'integrity', canonical: null }
      return { ok: true, blob: new Blob(parts as BlobPart[]), sha256 }
    }
    if (outcome.kind === 'failed') return { ok: false, key: outcome.key, canonical: outcome.canonical }
    if (request.signal?.aborted) return { ok: false, key: 'cancelled', canonical: null }
    await (deps.sleep ?? defaultSleep)(500 * attempt)
  }
  return { ok: false, key: 'interrupted', canonical: null }
}

/** Remonte d'un niveau : le parent annoncé par la liste, sinon les racines (`null`). */
export function parentOf(listing: { path?: string | null; parent?: string | null } | null): string | null {
  return listing?.parent ?? null
}

/** Taille lisible (octets, Ko, Mo, Go), en unités de 1024. */
export function formatSize(bytes: number | null | undefined, units: readonly string[]): string {
  if (bytes === null || bytes === undefined) return '—'
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit++
  }
  const shown = unit === 0 ? String(value) : value.toFixed(value < 10 ? 1 : 0)
  return `${shown} ${units[unit]}`
}

/** Forme d'un chemin rendu par l'agent : lecteur Windows (`C:\…`), partage UNC (`\\serveur\partage\…`), POSIX. */
export type PathShape = 'drive' | 'unc' | 'posix' | 'other'

export function pathShape(path: string): PathShape {
  if (/^[A-Za-z]:(?:[\\/]|$)/.test(path)) return 'drive'
  if (/^\\\\[^\\]+\\[^\\]+/.test(path)) return 'unc'
  if (path.startsWith('/')) return 'posix'
  return 'other'
}

export interface PathCrumb {
  label: string
  path: string
}

/**
 * Étapes du fil d'Ariane d'un chemin, découpé selon la forme du chemin et non selon le système du poste
 * (recette du 9/12, écart L) : `C:\Users\Public` → `C:`, `Users`, `Public` ; `\\srv\partage\a` →
 * `\\srv\partage`, `a` ; `/var/log` → `/`, `var`, `log`.
 */
export function pathCrumbs(path: string): PathCrumb[] {
  const shape = pathShape(path)
  if (shape === 'drive') {
    const parts = path.split(/[\\/]/).filter((p, i) => i === 0 || p)
    const root = `${parts[0]}\\`
    return parts.map((part, i) => ({ label: part, path: i === 0 ? root : `${root}${parts.slice(1, i + 1).join('\\')}` }))
  }
  if (shape === 'unc') {
    const [server, share, ...rest] = path.slice(2).split('\\').filter(Boolean)
    const root = `\\\\${server}\\${share}`
    return [{ label: root, path: `${root}\\` }, ...rest.map((part, i) => ({ label: part, path: `${root}\\${rest.slice(0, i + 1).join('\\')}` }))]
  }
  if (shape === 'posix') {
    const parts = path.split('/').filter(Boolean)
    return [{ label: '/', path: '/' }, ...parts.map((part, i) => ({ label: part, path: `/${parts.slice(0, i + 1).join('/')}` }))]
  }
  return [{ label: path, path }]
}

/**
 * Chemin d'un fichier à créer dans un répertoire listé : séparateur de la forme du chemin, à défaut celui du
 * système du poste.
 */
export function joinPath(directory: string, name: string, windows: boolean): string {
  const shape = pathShape(directory)
  const sep = shape === 'drive' || shape === 'unc' ? '\\' : shape === 'posix' ? '/' : windows ? '\\' : '/'
  return directory.endsWith(sep) ? `${directory}${name}` : `${directory}${sep}${name}`
}

/** Nom de fichier acceptable pour le poste (un seul composant, sans séparateur). */
export function validName(name: string, windows: boolean): boolean {
  const trimmed = name.trim()
  if (!trimmed || trimmed === '.' || trimmed === '..' || trimmed !== name) return false
  if (windows) return !/[<>:"/\\|?*\u0000-\u001f]/.test(name) && !/[. ]$/.test(name)
  return !/[/\u0000]/.test(name)
}
