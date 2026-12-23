// Résolution d'un défi de preuve de travail ALTCHA (server/lib/altcha.ts) dans le navigateur, à l'envoi du
// formulaire d'inscription (ADR 0035) : retrouver par essais le nombre dont l'empreinte est donnée. Écrit
// d'après le protocole, avec le SHA-256 de la console : ni widget, ni dépendance, ni service tiers.
//
// Le calcul rend la main à la page entre deux tranches : elle reste utilisable et peut l'interrompre.
import { Sha256 } from './sha256'

export interface AltchaChallenge {
  algorithm: string
  challenge: string
  maxnumber: number
  salt: string
  signature: string
}

/** Durée d'une tranche de calcul (ms). */
const SLICE_MS = 40
/** Essais entre deux lectures de l'horloge. */
const BATCH = 500

/** Solution encodée comme l'attend le serveur, ou `null` si le défi n'a pas de solution. */
export async function solveAltcha(c: AltchaChallenge, signal?: AbortSignal): Promise<string | null> {
  if (c.algorithm !== 'SHA-256') return null
  const encoder = new TextEncoder()
  const salt = encoder.encode(c.salt)
  let sliceEnd = performance.now() + SLICE_MS
  for (let number = 0; number <= c.maxnumber; number++) {
    if (number % BATCH === 0 && performance.now() >= sliceEnd) {
      await new Promise((resolve) => setTimeout(resolve, 0))
      signal?.throwIfAborted()
      sliceEnd = performance.now() + SLICE_MS
    }
    if (new Sha256().update(salt).update(encoder.encode(String(number))).hex() === c.challenge) {
      return btoa(JSON.stringify({ algorithm: c.algorithm, challenge: c.challenge, number, salt: c.salt, signature: c.signature }))
    }
  }
  return null
}
