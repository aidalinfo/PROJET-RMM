// Cache du jeton de la couture Better Auth ↔ services Rust (CDC C.4) : un jeton obtenu par
// /api/auth/token est réutilisé jusqu'à peu avant son expiration (champ `exp` du JWT), et une seule
// demande est en vol à la fois.

export interface TokenCache {
  get(): Promise<string>
  invalidate(): void
}

/** `exp` (secondes) d'un JWT compact, sans vérifier la signature (le service Rust la vérifie). */
export function jwtExpiry(token: string): number | null {
  const payload = token.split('.')[1]
  if (!payload) return null
  try {
    const base64 = payload.replace(/-/g, '+').replace(/_/g, '/').padEnd(Math.ceil(payload.length / 4) * 4, '=')
    const json = JSON.parse(atob(base64)) as { exp?: unknown }
    return typeof json.exp === 'number' ? json.exp : null
  } catch {
    return null
  }
}

export function createTokenCache(fetchToken: () => Promise<string>, options: { now?: () => number; marginMs?: number } = {}): TokenCache {
  const now = options.now ?? (() => Date.now())
  const margin = options.marginMs ?? 30_000
  let current: { token: string; expiresAtMs: number } | null = null
  let inflight: Promise<string> | null = null

  return {
    async get() {
      if (current && current.expiresAtMs - margin > now()) return current.token
      if (!inflight) {
        inflight = fetchToken()
          .then((token) => {
            const exp = jwtExpiry(token)
            // Jeton sans `exp` lisible : pas de mise en cache.
            current = exp ? { token, expiresAtMs: exp * 1000 } : null
            return token
          })
          .finally(() => {
            inflight = null
          })
      }
      return inflight
    },
    invalidate() {
      current = null
    },
  }
}
