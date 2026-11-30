// Téléchargement d'un installeur de l'agent depuis la console (ADR 0015) :
// `GET /agent-releases/{id}/file`, authentifié par le jeton de la console (pas de lien anonyme), puis
// **vérification du SHA-256** dans le navigateur avant d'enregistrer le fichier : un fichier dont
// l'empreinte diffère de celle du catalogue n'est jamais proposé à l'enregistrement.
import type { InjectionKey } from 'vue'

import { sha256Hex } from './sha256'

export interface DownloadableRelease {
  id: string
  file_name: string
  sha256: string
}

export type ReleaseDownloadResult =
  | { ok: true; blob: Blob }
  | { ok: false; reason: 'network' | 'forbidden' | 'not_found' | 'unavailable' | 'integrity' | 'generic' }

export type ReleaseDownloader = (release: DownloadableRelease) => Promise<ReleaseDownloadResult>

export const RELEASE_DOWNLOADER_KEY: InjectionKey<ReleaseDownloader> = Symbol('rmm-release-downloader')

export interface ReleaseDownloaderOptions {
  /** Base `…/api/v1`. */
  baseUrl: string
  getToken: () => string | Promise<string>
  onUnauthorized?: () => void
  fetch?: typeof fetch
}

/** URL du fichier d'une version publiée. */
export const releaseFileUrl = (baseUrl: string, id: string): string => `${baseUrl.replace(/\/+$/, '')}/agent-releases/${encodeURIComponent(id)}/file`

export function createReleaseDownloader(options: ReleaseDownloaderOptions): ReleaseDownloader {
  const doFetch = options.fetch ?? ((input, init) => fetch(input, init))
  return async (release) => {
    let response: Response
    try {
      const token = await options.getToken()
      response = await doFetch(releaseFileUrl(options.baseUrl, release.id), { headers: { Authorization: `Bearer ${token}` }, cache: 'no-store' })
    } catch {
      return { ok: false, reason: 'network' }
    }
    if (response.status === 401) options.onUnauthorized?.()
    if (response.status === 401 || response.status === 403) return { ok: false, reason: 'forbidden' }
    if (response.status === 404) return { ok: false, reason: 'not_found' }
    if (response.status === 503) return { ok: false, reason: 'unavailable' }
    if (!response.ok) return { ok: false, reason: 'generic' }
    let data: ArrayBuffer
    try {
      data = await response.arrayBuffer()
    } catch {
      return { ok: false, reason: 'network' }
    }
    if (sha256Hex(new Uint8Array(data)) !== release.sha256.toLowerCase()) return { ok: false, reason: 'integrity' }
    return { ok: true, blob: new Blob([data], { type: 'application/octet-stream' }) }
  }
}
