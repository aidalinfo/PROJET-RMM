// Page publique de téléchargement de l'agent Android (`/d/<identifiant>`, ADR 0027) : appels SANS compte à
// l'API Rust (`/download-pages/{slug}`), sans jeton de la console — le visiteur est l'utilisateur d'un
// téléphone, pas un membre. La page ne reçoit que l'APK courant et un lien de téléchargement de 10 minutes,
// jamais un jeton d'enrôlement. Le mot de passe n'est envoyé qu'en corps de requête POST.

import { apkDownloadUrl } from '~/utils/install-command'

export interface PublicApk {
  version: string
  file_name: string
  size_bytes: number
  sha256: string
}

export type PublicPage = { kind: 'ok'; passwordRequired: boolean; apk: PublicApk | null } | { kind: 'not_found' } | { kind: 'error' }

export type DownloadGrant =
  | { kind: 'ok'; apk: PublicApk; url: string }
  | { kind: 'password_required' | 'invalid_password' | 'no_apk' | 'not_found' | 'error' }
  | { kind: 'locked'; retryAfterSecs: number }

/** Identifiant de page plausible (32 caractères base64url) : un autre chemin n'interroge pas le serveur. */
export function plausibleSlug(slug: string): boolean {
  return /^[A-Za-z0-9_-]{32}$/.test(slug)
}

async function errorCode(response: Response): Promise<string | null> {
  try {
    const body = (await response.json()) as { code?: unknown }
    return typeof body.code === 'string' ? body.code : null
  } catch {
    return null
  }
}

export function createPublicDownloadClient(options: { baseUrl: string; fetch?: typeof fetch }) {
  const doFetch = options.fetch ?? ((input, init) => fetch(input, init))
  const base = options.baseUrl.replace(/\/+$/, '')
  // `credentials: 'omit'` : rien de la session éventuelle d'un membre ne part avec ces appels.
  const init = { credentials: 'omit', cache: 'no-store', referrerPolicy: 'no-referrer' } as const

  return {
    async page(slug: string): Promise<PublicPage> {
      if (!plausibleSlug(slug)) return { kind: 'not_found' }
      try {
        const response = await doFetch(`${base}/download-pages/${slug}`, init)
        if (response.status === 404) return { kind: 'not_found' }
        if (!response.ok) return { kind: 'error' }
        const body = (await response.json()) as { password_required: boolean; apk?: PublicApk | null }
        return { kind: 'ok', passwordRequired: body.password_required, apk: body.apk ?? null }
      } catch {
        return { kind: 'error' }
      }
    },

    async link(slug: string, password?: string): Promise<DownloadGrant> {
      if (!plausibleSlug(slug)) return { kind: 'not_found' }
      try {
        const response = await doFetch(`${base}/download-pages/${slug}/link`, {
          ...init,
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(password === undefined ? {} : { password }),
        })
        if (response.status === 201) {
          const body = (await response.json()) as { apk: PublicApk; path: string }
          const url = apkDownloadUrl(base, body.path)
          return url ? { kind: 'ok', apk: body.apk, url } : { kind: 'error' }
        }
        if (response.status === 429) {
          const retry = Number(response.headers.get('Retry-After'))
          return { kind: 'locked', retryAfterSecs: Number.isFinite(retry) && retry > 0 ? retry : 900 }
        }
        const code = await errorCode(response)
        if (code === 'password_required' || code === 'invalid_password' || code === 'no_apk' || code === 'not_found') return { kind: code }
        return { kind: 'error' }
      } catch {
        return { kind: 'error' }
      }
    },
  }
}

export type PublicDownloadClient = ReturnType<typeof createPublicDownloadClient>
