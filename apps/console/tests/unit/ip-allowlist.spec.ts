// Liste d'IP (S14, R11) : validation des CIDR alignée sur le serveur et garde-fous de la console.
import { describe, expect, it } from 'vitest'

import { accessFor, assessChange, needsConfirmation, parseCidr, type AllowEntry } from '../../app/utils/ip-allowlist'

const NOW = new Date('2026-11-27T12:00:00Z')
const LATER = '2026-12-01T00:00:00.000Z'
const SOONER = '2026-11-28T00:00:00.000Z'
const PAST = '2026-11-01T00:00:00.000Z'

describe('parseCidr', () => {
  it.each([
    ['198.51.100.0/24', '198.51.100.0/24', 24],
    ['  203.0.113.7  ', '203.0.113.7/32', 32],
    ['2001:db8::/32', '2001:db8::/32', 32],
    ['2001:0db8:0000::1', '2001:db8::1/128', 128],
    ['::ffff:192.0.2.1', '192.0.2.1/32', 32],
    ['0.0.0.0/0', '0.0.0.0/0', 0],
    ['::/0', '::/0', 0],
  ])('accepte %s → %s', (input, cidr, prefix) => {
    const r = parseCidr(input)
    expect(r).toEqual({ ok: true, value: { cidr, prefix, catchAll: prefix === 0 } })
  })

  it.each([
    ['', 'empty'],
    ['   ', 'empty'],
    ['10.0.0.1/24', 'hostBits'],
    ['2001:db8::1/32', 'hostBits'],
    ['10.0.0.0/33', 'syntax'],
    ['10.0.0/24', 'syntax'],
    ['0x0a.0.0.1', 'syntax'],
    ['010.0.0.1', 'syntax'],
    ['fe80::1%eth0', 'syntax'],
    ['10.0.0.0/', 'syntax'],
    ['10.0.0.0/-1', 'syntax'],
    ['exemple.fr', 'syntax'],
  ])('refuse %s (%s)', (input, error) => {
    expect(parseCidr(input)).toEqual({ ok: false, error })
  })
})

describe('accessFor (même sémantique que evaluate_allowlist)', () => {
  it('liste vide : non restreinte', () => {
    expect(accessFor([], '203.0.113.7', NOW)).toEqual({ kind: 'unrestricted' })
  })

  it('entrée permanente qui couvre : toujours', () => {
    expect(accessFor([{ cidr: '203.0.113.0/24' }], '203.0.113.7', NOW)).toEqual({ kind: 'always' })
  })

  it('IPv4 vue en IPv6 mappée : couverte', () => {
    expect(accessFor([{ cidr: '203.0.113.0/24' }], '::ffff:203.0.113.7', NOW).kind).toBe('always')
  })

  it('seulement des entrées qui expirent : jusqu’à la plus tardive', () => {
    const entries: AllowEntry[] = [
      { cidr: '203.0.113.0/24', expires_at: SOONER },
      { cidr: '203.0.113.7/32', expires_at: LATER },
    ]
    expect(accessFor(entries, '203.0.113.7', NOW)).toEqual({ kind: 'until', at: new Date(LATER) })
  })

  it('toutes les entrées expirées : fermée (pas « non restreinte »)', () => {
    expect(accessFor([{ cidr: '203.0.113.0/24', expires_at: PAST }], '203.0.113.7', NOW)).toEqual({ kind: 'denied' })
  })

  it('IP hors de la liste : refusée', () => {
    expect(accessFor([{ cidr: '198.51.100.0/24' }], '203.0.113.7', NOW)).toEqual({ kind: 'denied' })
  })
})

describe('assessChange : avertir avant de se couper', () => {
  const ip = '203.0.113.7'

  it('première entrée qui ne couvre pas l’IP courante : verrouillage', () => {
    const added = parseCidr('198.51.100.0/24')
    const a = assessChange([], [{ cidr: '198.51.100.0/24' }], ip, NOW, added.ok ? added.value : null)
    expect(a.locksOut).toBe(true)
    expect(needsConfirmation(a)).toBe(true)
  })

  it('entrée qui couvre l’IP courante : rien à confirmer', () => {
    const a = assessChange([], [{ cidr: '203.0.113.0/24' }], ip, NOW)
    expect(a).toEqual({ catchAll: false, locksOut: false, shortensAccessTo: null, liftsRestriction: false })
    expect(needsConfirmation(a)).toBe(false)
  })

  it('0.0.0.0/0 : avertissement explicite même sans verrouillage', () => {
    const added = parseCidr('0.0.0.0/0')
    const a = assessChange([], [{ cidr: '0.0.0.0/0' }], ip, NOW, added.ok ? added.value : null)
    expect(a.catchAll).toBe(true)
    expect(a.locksOut).toBe(false)
    expect(needsConfirmation(a)).toBe(true)
  })

  it('supprimer la seule entrée qui couvre l’IP alors qu’il en reste d’autres : verrouillage', () => {
    const before = [{ id: 'a', cidr: '203.0.113.0/24' }, { id: 'b', cidr: '198.51.100.0/24' }]
    const a = assessChange(before, before.filter((e) => e.id !== 'a'), ip, NOW)
    expect(a.locksOut).toBe(true)
  })

  it('supprimer la dernière entrée : la restriction est levée, pas de verrouillage', () => {
    const a = assessChange([{ cidr: '203.0.113.0/24' }], [], ip, NOW)
    expect(a.locksOut).toBe(false)
    expect(a.liftsRestriction).toBe(true)
    expect(needsConfirmation(a)).toBe(true)
  })

  it('poser une expiration sur l’entrée qui couvre l’IP : accès raccourci', () => {
    const a = assessChange([{ id: 'a', cidr: '203.0.113.0/24' }], [{ id: 'a', cidr: '203.0.113.0/24', expires_at: LATER }], ip, NOW)
    expect(a.shortensAccessTo).toEqual(new Date(LATER))
    expect(a.locksOut).toBe(false)
  })

  it('expiration déjà passée sur la seule entrée couvrante : verrouillage', () => {
    const a = assessChange([{ id: 'a', cidr: '203.0.113.0/24' }], [{ id: 'a', cidr: '203.0.113.0/24', expires_at: PAST }], ip, NOW)
    expect(a.locksOut).toBe(true)
  })

  it('retirer une entrée qui ne concerne pas l’IP courante : rien à confirmer', () => {
    const before = [{ id: 'a', cidr: '203.0.113.0/24' }, { id: 'b', cidr: '198.51.100.0/24' }]
    expect(needsConfirmation(assessChange(before, before.filter((e) => e.id !== 'b'), ip, NOW))).toBe(false)
  })
})
