// Liens vers les pages juridiques du service hébergé (issues #142 à #146) : construits depuis l'URL de base
// configurée (NUXT_PUBLIC_LEGAL_BASE_URL), jamais d'une adresse écrite dans le code. Sans configuration, ou
// avec une valeur douteuse, aucun lien : une installation auto-hébergée n'affiche pas les conditions de l'éditeur.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { LEGAL_PATHS, legalLinks } from '../../app/utils/legal'

describe('liens juridiques de la console', () => {
  it('sans URL de base : aucun lien', () => {
    expect(legalLinks(undefined)).toEqual([])
    expect(legalLinks({})).toEqual([])
    expect(legalLinks({ baseUrl: '  ' })).toEqual([])
  })

  it('quatre pages sous l’URL de base, avec ou sans barre finale', () => {
    for (const baseUrl of ['https://pages.example.test', 'https://pages.example.test/']) {
      expect(legalLinks({ baseUrl })).toEqual([
        { page: 'notice', href: 'https://pages.example.test/juridique/mentions-legales.html' },
        { page: 'privacy', href: 'https://pages.example.test/juridique/confidentialite.html' },
        { page: 'terms', href: 'https://pages.example.test/juridique/cgu.html' },
        { page: 'sales', href: 'https://pages.example.test/juridique/cgv.html' },
      ])
    }
  })

  it('une URL de base avec un chemin garde ce chemin', () => {
    expect(legalLinks({ baseUrl: 'https://example.test/rmm' })[0]!.href).toBe('https://example.test/rmm/juridique/mentions-legales.html')
  })

  it('http seulement en boucle locale (aperçu), jamais vers un autre hôte', () => {
    expect(legalLinks({ baseUrl: 'http://localhost:3000' })).toHaveLength(4)
    expect(legalLinks({ baseUrl: 'http://127.0.0.1:3000' })).toHaveLength(4)
    expect(legalLinks({ baseUrl: 'http://pages.example.test' })).toEqual([])
  })

  it('valeur invalide ou douteuse : aucun lien plutôt qu’un lien faux', () => {
    for (const baseUrl of ['pages.example.test', 'javascript:alert(1)', 'https://user:pass@pages.example.test', 'https://pages.example.test/?x=1', 'https://pages.example.test/#a']) {
      expect(legalLinks({ baseUrl }), baseUrl).toEqual([])
    }
  })

  it('chaque chemin désigne une page servie par la landing', () => {
    for (const path of Object.values(LEGAL_PATHS)) {
      expect(() => readFileSync(new URL(`../../../landing/${path}`, import.meta.url)), path).not.toThrow()
    }
  })

  it('aucune adresse de page publique écrite dans la console', () => {
    for (const file of ['../../app/utils/legal.ts', '../../app/components/LegalLinks.vue', '../../nuxt.config.ts']) {
      expect(readFileSync(new URL(file, import.meta.url), 'utf8'), file).not.toMatch(/pulsemyit\.fr/)
    }
  })
})
