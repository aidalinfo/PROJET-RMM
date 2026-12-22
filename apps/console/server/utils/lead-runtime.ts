// État partagé des routes publiques des formulaires (issue #205) : configuration lue une fois.
import { verifyAltchaPayload } from '../lib/altcha'
import { loadLeadConfig, type LeadConfig } from '../lib/lead'
import { usedChallenges } from './altcha-runtime'

let config: { value: LeadConfig | null } | null = null

export function leadConfig(): LeadConfig | null {
  if (!config) {
    try {
      config = { value: loadLeadConfig() }
    } catch (error) {
      // Valeur mal écrite : la fonction reste fermée (503) et la cause est dite une fois, sans secret.
      console.error('[lead] configuration invalide :', error instanceof Error ? error.message : 'inconnue')
      config = { value: null }
    }
  }
  return config.value
}

export function verifyAltcha(payload: unknown, now?: number): boolean {
  const key = leadConfig()?.altchaKey
  return key ? verifyAltchaPayload(payload, key, usedChallenges, now) : false
}
