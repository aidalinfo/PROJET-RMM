// Écran « Serveur » : seuils des certificats et de la sauvegarde, durées, parts bornées.
import { describe, expect, it } from 'vitest'

import { backupState, certificateState, durationParts, share, toneClass } from '../../app/utils/server-status'

const NOW = new Date('2026-11-30T12:00:00Z')

describe('certificateState', () => {
  it('valide, bientôt échu, expiré, sans échéance, inconnu', () => {
    expect(certificateState('2027-03-01T00:00:00Z', NOW)).toMatchObject({ tone: 'ok', kind: 'valid', days: 90 })
    expect(certificateState('2026-12-20T12:00:00Z', NOW)).toMatchObject({ tone: 'warning', kind: 'expiring', days: 20 })
    expect(certificateState('2026-11-30T11:59:59Z', NOW)).toMatchObject({ tone: 'danger', kind: 'expired' })
    expect(certificateState('4096-01-01T00:00:00Z', NOW)).toEqual({ tone: 'ok', kind: 'never', days: null })
    expect(certificateState(null, NOW)).toEqual({ tone: 'neutral', kind: 'unknown', days: null })
    expect(certificateState('pas une date', NOW).kind).toBe('unknown')
  })

  it('30 jours pile : encore valide ; 29 : à surveiller', () => {
    expect(certificateState('2026-12-30T12:00:00Z', NOW).kind).toBe('valid')
    expect(certificateState('2026-12-29T12:00:00Z', NOW).kind).toBe('expiring')
  })
})

describe('backupState', () => {
  it('à jour sous 26 h, en retard jusqu’à 7 jours, trop ancienne ensuite, aucune', () => {
    expect(backupState('2026-11-29T11:00:00Z', NOW)).toEqual({ tone: 'ok', kind: 'recent' })
    expect(backupState('2026-11-29T09:00:00Z', NOW)).toEqual({ tone: 'warning', kind: 'late' })
    expect(backupState('2026-11-23T13:00:00Z', NOW)).toEqual({ tone: 'warning', kind: 'late' })
    expect(backupState('2026-11-20T12:00:00Z', NOW)).toEqual({ tone: 'danger', kind: 'stale' })
    expect(backupState(null, NOW)).toEqual({ tone: 'danger', kind: 'none' })
  })
})

describe('durationParts', () => {
  it('les deux plus grandes unités non nulles', () => {
    expect(durationParts(3 * 86400 + 2 * 3600 + 59)).toEqual([{ unit: 'd', value: 3 }, { unit: 'h', value: 2 }])
    expect(durationParts(86400 + 30 * 60)).toEqual([{ unit: 'd', value: 1 }])
    expect(durationParts(2 * 3600 + 5 * 60)).toEqual([{ unit: 'h', value: 2 }, { unit: 'm', value: 5 }])
    expect(durationParts(42)).toEqual([{ unit: 'm', value: 0 }])
    expect(durationParts(-5)).toEqual([{ unit: 'm', value: 0 }])
  })
})

describe('share et toneClass', () => {
  it('part bornée, total nul sans division', () => {
    expect(share(3, 4)).toBe(0.75)
    expect(share(5, 4)).toBe(1)
    expect(share(-1, 4)).toBe(0)
    expect(share(1, 0)).toBe(0)
  })

  it('une classe de couleur par état', () => {
    expect(toneClass('ok')).toContain('--ok')
    expect(toneClass('warning')).toContain('--warn')
    expect(toneClass('danger')).toContain('--err')
    expect(toneClass('neutral')).toContain('--surface-2')
  })
})
