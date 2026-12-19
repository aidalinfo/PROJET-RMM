import { describe, expect, it } from 'vitest'

import { checkSource } from '../../server/lib/source-check'

const SHA = 'a'.repeat(40)
const repo = 'https://git.example.test/acme/palmi'

describe('contrôle du source au démarrage (AGPL § 13)', () => {
  it('source configuré (commit ou tag) : rien à signaler, en production comme ailleurs', () => {
    for (const source of [{ repository: repo, commit: SHA }, { repository: repo, ref: 'refs/tags/v1.2.3' }]) {
      for (const nodeEnv of ['production', 'development', undefined]) {
        expect(checkSource(source, { nodeEnv })).toEqual({ verdict: 'ok', lines: [] })
      }
    }
  })

  it('production sans source (absent, partiel, non https) : refus de démarrer, bandeau explicite', () => {
    for (const source of [undefined, {}, { repository: repo }, { commit: SHA }, { repository: 'http://x', commit: SHA }]) {
      const result = checkSource(source, { nodeEnv: 'production' })
      expect(result.verdict).toBe('refuse')
      expect(result.lines.join('\n')).toMatch(/REFUS DE DÉMARRER/)
      expect(result.lines.join('\n')).toMatch(/NUXT_PUBLIC_SOURCE_REPOSITORY/)
    }
  })

  it('production avec URL locale ET écoute sur 127.0.0.1, sans source : REFUS (un proxy peut relayer Internet vers la boucle locale)', () => {
    // La règle ne lit plus ni BETTER_AUTH_URL ni HOST : aucune exception locale n'existe, même passée dans l'environnement.
    const env = { nodeEnv: 'production', baseUrl: 'http://localhost:3000', listenHost: '127.0.0.1' } as Parameters<typeof checkSource>[1]
    const result = checkSource({}, env)
    expect(result.verdict).toBe('refuse')
    expect(result.lines.join('\n')).toMatch(/aucune exception, même en boucle locale/)
    expect(checkSource({}, { nodeEnv: 'production' }).verdict).toBe('refuse')
  })

  it('hors production (développement, test, non défini) sans source : avertissement, démarrage permis', () => {
    for (const nodeEnv of ['development', 'test', undefined]) {
      const result = checkSource({}, { nodeEnv })
      expect(result.verdict, String(nodeEnv)).toBe('warn')
      expect(result.lines.join('\n')).toMatch(/Démarrage permis \(hors production\)/)
    }
  })
})
