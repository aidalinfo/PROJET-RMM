// Liens de la mention « logiciel libre » de l'aide (issue #254) : dérivés de l'adresse du dépôt configurée.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { aboutLinks } from '../../app/utils/about'

describe('liens de la mention logiciel libre', () => {
  it('sans adresse : aucun lien', () => {
    expect(aboutLinks(undefined)).toBeNull()
    expect(aboutLinks('  ')).toBeNull()
  })

  it('licence et sécurité sous l’adresse du dépôt, avec ou sans barre finale', () => {
    for (const url of ['https://git.example.test/org/depot', 'https://git.example.test/org/depot/']) {
      expect(aboutLinks(url)).toEqual({
        license: 'https://git.example.test/org/depot/blob/main/LICENSE',
        security: 'https://git.example.test/org/depot/blob/main/SECURITY.md',
      })
    }
  })

  it('refuse une adresse douteuse', () => {
    for (const url of ['http://git.example.test/o/d', 'https://u:p@git.example.test/o/d', 'https://git.example.test/o/d?x=1', 'https://git.example.test/o/d#f', 'pas une adresse']) {
      expect(aboutLinks(url)).toBeNull()
    }
  })
})

describe('copie locale de la licence', () => {
  it('public/LICENSE.txt est identique à LICENSE (servie par la console, sans réseau)', () => {
    const racine = readFileSync(new URL('../../../../LICENSE', import.meta.url), 'utf8')
    const copie = readFileSync(new URL('../../public/LICENSE.txt', import.meta.url), 'utf8')
    expect(copie).toBe(racine)
  })
})
