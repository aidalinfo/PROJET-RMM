// Cache du jeton de la couture Better Auth ↔ services Rust (CDC C.4) : un jeton obtenu par
// /api/auth/token est réutilisé jusqu'à peu avant son expiration, et une seule demande est en vol à la
// fois.
//
// Expiration mesurée sur l'horloge du navigateur : durée de vie `exp - iat` comptée depuis la réception
// (une horloge de poste en retard ne fait pas présenter un jeton déjà expiré pour le serveur). Marge de
// renouvellement : 30 s par défaut (jeton de 5 min, ADR 0002), bornée à la moitié de la durée de vie
// pour qu'un jeton court soit tout de même réutilisé.

export interface TokenCache {
  get(): Promise<string>
  invalidate(): void
}

function jwtClaims(token: string): { exp?: unknown; iat?: unknown } | null {
  const payload = token.split('.')[1]
  if (!payload) return null
  try {
    const base64 = payload.replace(/-/g, '+').replace(/_/g, '/').padEnd(Math.ceil(payload.length / 4) * 4, '=')
    const json = JSON.parse(atob(base64)) as unknown
    return json && typeof json === 'object' ? (json as { exp?: unknown; iat?: unknown }) : null
  } catch {
    return null
  }
}

/** `exp` (secondes) d'un JWT compact, sans vérifier la signature (le service Rust la vérifie). */
export function jwtExpiry(token: string): number | null {
  const exp = jwtClaims(token)?.exp
  return typeof exp === 'number' ? exp : null
}

/** Durée de vie (`exp - iat`, en secondes) d'un JWT compact, `null` si l'un manque ou si elle est nulle. */
export function jwtLifetime(token: string): number | null {
  const claims = jwtClaims(token)
  if (typeof claims?.exp !== 'number' || typeof claims.iat !== 'number') return null
  const lifetime = claims.exp - claims.iat
  return lifetime > 0 ? lifetime : null
}

export const DEFAULT_TOKEN_MARGIN_MS = 30_000

export function createTokenCache(fetchToken: () => Promise<string>, options: { now?: () => number; marginMs?: number } = {}): TokenCache {
  const now = options.now ?? (() => Date.now())
  const marginMs = options.marginMs ?? DEFAULT_TOKEN_MARGIN_MS
  let current: { token: string; renewAtMs: number } | null = null
  let inflight: Promise<string> | null = null
  // Incrémenté par `invalidate` : un jeton demandé avant (ancienne organisation active) n'est pas gardé.
  let generation = 0

  return {
    async get() {
      if (current && current.renewAtMs > now()) return current.token
      if (!inflight) {
        const requestedIn = generation
        inflight = fetchToken()
          .then((token) => {
            if (requestedIn === generation) current = cacheEntry(token, now(), marginMs)
            return token
          })
          .finally(() => {
            inflight = null
          })
      }
      return inflight
    },
    invalidate() {
      generation += 1
      current = null
    },
  }
}

/**
 * Instant (horloge locale, ms) où renouveler `token` reçu à `receivedAtMs` ; `null` = ne pas le mettre en
 * cache (jeton sans `exp` lisible).
 */
function cacheEntry(token: string, receivedAtMs: number, marginMs: number): { token: string; renewAtMs: number } | null {
  const lifetime = jwtLifetime(token)
  if (lifetime) {
    const lifetimeMs = lifetime * 1000
    return { token, renewAtMs: receivedAtMs + lifetimeMs - Math.min(marginMs, lifetimeMs / 2) }
  }
  // Sans `iat` : repli sur `exp` lu avec l'horloge locale.
  const exp = jwtExpiry(token)
  return exp ? { token, renewAtMs: exp * 1000 - marginMs } : null
}
