// Classification et gravité des correctifs Windows (#202) : la valeur brute de Windows Update, anglaise ou
// française selon la langue du système, ramenée à une clé traduite dans les deux langues de la console.
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { classificationKey, isSecurityUpdate, severityKey, UPDATE_CLASSIFICATIONS, UPDATE_SEVERITIES } from '../../app/utils/windows-updates'

const root = new URL('../../', import.meta.url).pathname
const locale = (code: string) => JSON.parse(readFileSync(join(root, 'i18n/locales', `${code}.json`), 'utf8')) as { updates: { classification: Record<string, string>; severity: Record<string, string> } }

describe('classification d’un correctif', () => {
  it('noms anglais de Windows Update', () => {
    expect(classificationKey('Security Updates')).toBe('security')
    expect(classificationKey('Critical Updates')).toBe('critical')
    expect(classificationKey('Definition Updates')).toBe('definition')
    expect(classificationKey('Updates')).toBe('updates')
    expect(classificationKey('Update Rollups')).toBe('rollups')
    expect(classificationKey('Drivers')).toBe('drivers')
    expect(classificationKey('Service Packs')).toBe('servicePacks')
    expect(classificationKey('Feature Packs')).toBe('featurePacks')
    expect(classificationKey('Tools')).toBe('tools')
    expect(classificationKey('Upgrades')).toBe('upgrades')
  })

  it('noms d’un Windows français, casse et accents indifférents', () => {
    expect(classificationKey('Mises à jour de sécurité')).toBe('security')
    expect(classificationKey('MISES A JOUR DE SECURITE')).toBe('security')
    expect(classificationKey('Mises à jour critiques')).toBe('critical')
    expect(classificationKey('Mises à jour de définitions')).toBe('definition')
    expect(classificationKey(' Mises  à jour ')).toBe('updates')
    expect(classificationKey('Pilotes')).toBe('drivers')
  })

  it('variante de libellé qui parle de sécurité : toujours une mise à jour de sécurité', () => {
    expect(classificationKey('Mises à jour de la sécurité')).toBe('security')
    expect(classificationKey('Security Update')).toBe('security')
    expect(isSecurityUpdate('Mises à jour de la sécurité')).toBe(true)
  })

  it('valeur inconnue ou absente : pas de clé', () => {
    expect(classificationKey('Microsoft Defender Antivirus')).toBeNull()
    expect(classificationKey(null)).toBeNull()
    expect(classificationKey('')).toBeNull()
  })

  it('« Tout cocher : sécurité » reconnaît les correctifs de sécurité dans les deux langues', () => {
    expect(isSecurityUpdate('Security Updates')).toBe(true)
    expect(isSecurityUpdate('Mises à jour de sécurité')).toBe(true)
    expect(isSecurityUpdate('Definition Updates')).toBe(false)
    expect(isSecurityUpdate(null)).toBe(false)
  })
})

describe('gravité MSRC', () => {
  it('valeurs de Windows Update', () => {
    expect(severityKey('Critical')).toBe('critical')
    expect(severityKey('Important')).toBe('important')
    expect(severityKey('Moderate')).toBe('moderate')
    expect(severityKey('Low')).toBe('low')
    expect(severityKey('Critique')).toBe('critical')
  })

  it('« Unspecified », vide ou absente : pas de gravité', () => {
    expect(severityKey('Unspecified')).toBeNull()
    expect(severityKey('')).toBeNull()
    expect(severityKey(null)).toBeNull()
  })
})

describe('libellés', () => {
  it('chaque classification et chaque gravité est traduite en français et en anglais', () => {
    for (const code of ['fr', 'en']) {
      const { updates } = locale(code)
      for (const key of UPDATE_CLASSIFICATIONS) expect(updates.classification[key], `${code} ${key}`).toBeTruthy()
      for (const key of UPDATE_SEVERITIES) expect(updates.severity[key], `${code} ${key}`).toBeTruthy()
    }
    expect(locale('fr').updates.classification.security).toBe('Mises à jour de sécurité')
    expect(locale('fr').updates.severity.critical).toBe('Critique')
  })
})
