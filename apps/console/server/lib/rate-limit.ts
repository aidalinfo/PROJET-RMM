// Limites de débit des routes Nitro de la console (formulaires publics, onboarding). Le limiteur de Better
// Auth (auth.ts, `RATE_LIMIT`) est interne à ses propres chemins et ne se branche pas sur une route Nitro :
// même principe (fenêtre glissante en mémoire du processus, une seule instance de console), sous une forme
// réutilisable. Aucune dépendance à h3 ni à Nuxt.

import ipaddr from 'ipaddr.js'

import { parseIp } from './ip-filter'

export interface RateLimiter {
  /** Compte une requête de `key` ; renvoie les secondes à attendre si la limite est atteinte, sinon `null`. */
  hit(key: string, now?: number): number | null
  /** Rend la place comptée pour `key` à l'instant `at` (celui passé à `hit`) : la requête n'a rien consommé. */
  release(key: string, at: number): void
}

export function createRateLimiter(max: number, windowMs: number, maxKeys = 10_000): RateLimiter {
  const hits = new Map<string, number[]>()
  return {
    release(key, at) {
      const recent = hits.get(key)
      const index = recent?.lastIndexOf(at) ?? -1
      if (recent && index >= 0) recent.splice(index, 1)
    },
    hit(key, now = Date.now()) {
      const recent = (hits.get(key) ?? []).filter((t) => now - t < windowMs)
      if (recent.length >= max) {
        hits.set(key, recent)
        return Math.max(1, Math.ceil((recent[0]! + windowMs - now) / 1000))
      }
      recent.push(now)
      hits.set(key, recent)
      if (hits.size > maxKeys) {
        // Borne mémoire : on retire d'abord les clés dont la fenêtre est écoulée, puis les plus anciennes.
        for (const [k, v] of hits) if (v.every((t) => now - t >= windowMs)) hits.delete(k)
        while (hits.size > maxKeys) hits.delete(hits.keys().next().value as string)
      }
      return null
    },
  }
}

/**
 * Clé de débit d'un client anonyme (issue #306) : l'adresse IPv4, ou le préfixe /64 d'une adresse IPv6 (un
 * client qui dispose d'un /64 en change à chaque requête ; une IPv4 projetée en IPv6 compte comme l'IPv4).
 * Adresse absente ou illisible : `unknown`, un seul compteur partagé.
 */
export function clientRateKey(raw: string | null | undefined): string {
  const ip = raw ? parseIp(raw) : null
  if (!ip) return 'unknown'
  if (ip.kind() === 'ipv4') return ip.toString()
  const parts = (ip as ipaddr.IPv6).parts.slice(0, 4)
  return `${new ipaddr.IPv6([...parts, 0, 0, 0, 0]).toString()}/64`
}
