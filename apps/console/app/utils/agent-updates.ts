// Auto-mise à jour des agents (mécanisme 7, ADR 0007) : états des campagnes et des machines, bornes du
// formulaire, regroupement des versions publiées, et publication d'un binaire
// (`PUT /agent-releases?…`, corps **en flux brut** `application/octet-stream`, réservée à
// l'administrateur de l'instance). La taille et l'empreinte SHA-256 sont calculées par le serveur.
import type { Schemas } from '@rmm/api-client'
import type { InjectionKey } from 'vue'

import type { UploadProgress, UploadXhr } from './package-upload'

export type CampaignStatus = Schemas['CampaignStatusDto']
export type UpdateTargetStatus = Schemas['UpdateTargetStatusDto']
export type AgentRelease = Schemas['AgentReleaseDto']
export type ReleaseOs = Schemas['OsFamilyDto']
export type ReleaseArch = Schemas['ArchDto']
export type ReleaseKind = Schemas['ReleaseKindDto']

export const CAMPAIGN_STATUSES: readonly CampaignStatus[] = ['running', 'stopped', 'completed', 'cancelled', 'expired']
export const UPDATE_TARGET_STATUSES: readonly UpdateTargetStatus[] = [
  'pending', 'sent', 'downloading', 'verified', 'awaiting_user', 'succeeded', 'rejected', 'rolled_back', 'unsupported', 'failed', 'skipped', 'cancelled',
]
export const RELEASE_OS: readonly ReleaseOs[] = ['windows', 'linux', 'macos', 'android']
export const RELEASE_ARCH: readonly ReleaseArch[] = ['x86_64', 'aarch64']

/** Types de fichier publiables pour un système : le binaire nu partout, les paquets deb et rpm sous Linux (ADR 0015). */
export function kindsFor(os: ReleaseOs): readonly ReleaseKind[] {
  return os === 'linux' ? ['binary', 'deb', 'rpm'] : ['binary']
}

/** Bornes du formulaire (celles du serveur). */
export const CAMPAIGN_LIMITS = {
  batchSize: { min: 1, max: 1000, default: 10 },
  threshold: { min: 0, max: 100, default: 20 },
  rollbackAfter: { min: 30, max: 3600, default: 300 },
  /** Échéance de la campagne, en heures (1 heure à 90 jours ; 7 jours par défaut). */
  deadlineHours: { min: 1, max: 2160, default: 168 },
} as const

/** Version acceptée par l'agent : lettres, chiffres, « . - + _ », 64 caractères, sans point initial. */
export const isValidVersion = (value: string): boolean => /^[0-9A-Za-z][0-9A-Za-z.+_-]{0,63}$/.test(value)

export const isRunningCampaign = (status: CampaignStatus): boolean => status === 'running'

/**
 * Machines où la mise à jour est en cours (ordre envoyé, téléchargement, période d'essai, installation
 * à confirmer par l'utilisateur d'un téléphone Android).
 */
export const IN_FLIGHT: readonly UpdateTargetStatus[] = ['sent', 'downloading', 'verified', 'awaiting_user']
/** Échecs de la nouvelle version (comptés pour l'arrêt automatique de la campagne). */
export const FAILURES: readonly UpdateTargetStatus[] = ['rejected', 'rolled_back', 'failed']

/** Ton d'affichage d'un état de machine : succès, échec, en cours ou neutre. */
export function targetTone(status: UpdateTargetStatus): 'ok' | 'err' | 'active' | 'neutral' {
  if (status === 'succeeded') return 'ok'
  if ((FAILURES as readonly string[]).includes(status)) return 'err'
  if ((IN_FLIGHT as readonly string[]).includes(status)) return 'active'
  return 'neutral'
}

/**
 * Versions publiées distinctes (non retirées) qu'une campagne peut viser, de la plus récente à la plus
 * ancienne : celles qui ont un binaire (un paquet deb ou rpm seul ne sert qu'à l'installation).
 */
export function publishedVersions(releases: readonly AgentRelease[]): string[] {
  const seen = new Map<string, string>()
  for (const r of releases) {
    if (r.retired_at || r.kind !== 'binary') continue
    const prev = seen.get(r.version)
    if (!prev || r.published_at > prev) seen.set(r.version, r.published_at)
  }
  return [...seen.entries()].sort((a, b) => b[1].localeCompare(a[1])).map(([v]) => v)
}

/** Empreinte abrégée pour les tableaux (l'empreinte entière est dans l'infobulle). */
export const shortSha = (sha: string): string => (sha.length > 16 ? `${sha.slice(0, 12)}…` : sha)

export interface ReleaseToPublish {
  version: string
  os_family: ReleaseOs
  arch: ReleaseArch
  /** `binary` par défaut. */
  kind?: ReleaseKind
  notes: string
}

/** URL de publication : paramètres de la version en requête, le binaire en corps. */
export function publishUrl(baseUrl: string, release: ReleaseToPublish, fileName: string): string {
  const query = new URLSearchParams({
    version: release.version,
    os_family: release.os_family,
    arch: release.arch,
    kind: release.kind ?? 'binary',
    file_name: fileName,
  })
  if (release.notes.trim()) query.set('notes', release.notes.trim())
  return `${baseUrl.replace(/\/+$/, '')}/agent-releases?${query.toString()}`
}

export type PublishResult =
  | { ok: true; release: AgentRelease }
  /** `status` 0 : connexion coupée. */
  | { ok: false; status: number; code?: string }

export type ReleasePublisher = (release: ReleaseToPublish, file: File, onProgress: (progress: UploadProgress) => void) => Promise<PublishResult>

export const RELEASE_PUBLISHER_KEY: InjectionKey<ReleasePublisher> = Symbol('rmm-release-publisher')

export interface ReleasePublisherOptions {
  /** Base `…/api/v1`. */
  baseUrl: string
  getToken: () => string | Promise<string>
  onUnauthorized?: () => void
  createXhr?: () => UploadXhr
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text)
  } catch {
    return null
  }
}

/** Clé de traduction d'un refus de publication. */
export function publishErrorKey(result: { status: number; code?: string }): string {
  if (result.status === 0) return 'agentUpdates.publish.errors.network'
  if (result.status === 403) return 'agentUpdates.publish.errors.forbidden'
  if (result.status === 409) return 'agentUpdates.publish.errors.exists'
  if (result.status === 413) return 'agentUpdates.publish.errors.tooLarge'
  if (result.status === 503) return 'agentUpdates.publish.errors.unavailable'
  if (result.status === 400) return 'agentUpdates.publish.errors.invalid'
  return 'agentUpdates.publish.errors.generic'
}

export function createReleasePublisher(options: ReleasePublisherOptions): ReleasePublisher {
  const createXhr = options.createXhr ?? (() => new XMLHttpRequest() as unknown as UploadXhr)
  return async (release, file, onProgress) => {
    const token = await options.getToken()
    const url = publishUrl(options.baseUrl, release, file.name)
    return new Promise<PublishResult>((resolve) => {
      const xhr = createXhr()
      xhr.upload.onprogress = (event) => {
        onProgress({ loaded: event.loaded, total: event.lengthComputable ? event.total : file.size })
      }
      xhr.onload = () => {
        const body = parseJson(xhr.responseText) as { code?: unknown } | null
        if (xhr.status === 201 && body && typeof body === 'object' && 'id' in body) {
          onProgress({ loaded: file.size, total: file.size })
          resolve({ ok: true, release: body as unknown as AgentRelease })
          return
        }
        if (xhr.status === 401) options.onUnauthorized?.()
        resolve({ ok: false, status: xhr.status, code: typeof body?.code === 'string' ? body.code : undefined })
      }
      xhr.onerror = () => resolve({ ok: false, status: 0 })
      xhr.onabort = () => resolve({ ok: false, status: 0 })
      xhr.open('PUT', url)
      xhr.setRequestHeader('Authorization', `Bearer ${token}`)
      xhr.setRequestHeader('Content-Type', 'application/octet-stream')
      xhr.send(file)
    })
  }
}
