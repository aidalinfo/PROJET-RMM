// Initiales des avatars (#125) : lettres et chiffres seulement, deux au plus.
import { describe, expect, it } from 'vitest'

import { avatarStyle, initials } from '~/utils/avatar'

describe('initials', () => {
  it.each([
    ['Aidalinfo (interne)', 'AI'],
    ['Claire Morel', 'CM'],
    ['  jean   dupont  durand ', 'JD'],
    ['« Cabinet » Morel', 'CM'],
    ['3D Studio', '3S'],
    ['élodie', 'É'],
    ['(—)', '?'],
    ['', '?'],
    [null, '?'],
    [undefined, '?'],
  ])('%s → %s', (name, expected) => {
    expect(initials(name)).toBe(expected)
  })
})

describe('avatarStyle', () => {
  it('ne pose que la teinte : les couleurs suivent le thème (classe rmm-avatar)', () => {
    const style = avatarStyle('claire@example.test')
    expect(Object.keys(style)).toEqual(['--avatar-hue'])
    expect(Number(style['--avatar-hue'])).toBeGreaterThanOrEqual(0)
    expect(avatarStyle('claire@example.test')).toEqual(style)
  })
})
