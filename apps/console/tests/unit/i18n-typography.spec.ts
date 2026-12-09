// Vocabulaire et typographie des fichiers de langue (brandbook, page Voix et glossaire ; #124, #136) :
// vrais pluriels au lieu de « (s) », apostrophe typographique en français, pas de tiret long comme
// séparateur, pas d'abréviation « admin. ». Les pluriels se rendent selon le nombre dans les deux langues.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'

import { pluralRules } from '../../i18n/plural-rules'

type Tree = { [key: string]: string | Tree }
const load = (code: string): Tree => JSON.parse(readFileSync(new URL(`../../i18n/locales/${code}.json`, import.meta.url), 'utf8')) as Tree
function flat(tree: Tree, prefix = ''): [string, string][] {
  return Object.entries(tree).flatMap(([k, v]) => (typeof v === 'string' ? [[prefix + k, v] as [string, string]] : flat(v, `${prefix}${k}.`)))
}
const fr = load('fr')
const en = load('en')

describe('typographie des fichiers de langue', () => {
  it.each([['fr', fr], ['en', en]] as const)('%s : aucun pluriel en « (s) »', (_code, tree) => {
    expect(flat(tree).filter(([, v]) => /\((s|es|x|ies)\)/.test(v))).toEqual([])
  })

  it('fr : apostrophe typographique partout (hors littéraux vue-i18n {\'…\'})', () => {
    expect(flat(fr).filter(([, v]) => /(?<!\{)'(?!\})/.test(v))).toEqual([])
  })

  it.each([['fr', fr], ['en', en]] as const)('%s : pas de tiret long entre deux mots (séparateur « · »)', (_code, tree) => {
    expect(flat(tree).filter(([, v]) => / — /.test(v))).toEqual([])
  })

  it('fr : pas d’abréviation « admin. »', () => {
    expect(flat(fr).filter(([, v]) => /\badmin\./.test(v))).toEqual([])
  })

  it('un message au pluriel a deux formes, dans les deux langues', () => {
    const frMap = new Map(flat(fr))
    const wrong = flat(en)
      .filter(([k, v]) => v.includes(' | ') || frMap.get(k)?.includes(' | '))
      .filter(([k, v]) => v.split(' | ').length !== 2 || frMap.get(k)?.split(' | ').length !== 2)
    expect(wrong).toEqual([])
  })
})

describe('rendu des pluriels', () => {
  const i18n = createI18n({ legacy: false, locale: 'fr', fallbackLocale: false, messages: { fr, en }, pluralRules })
  const t = i18n.global.t

  it.each([
    ['fr', 0, '0 appareil sélectionné'],
    ['fr', 1, '1 appareil sélectionné'],
    ['fr', 2, '2 appareils sélectionnés'],
    ['en', 0, '0 devices selected'],
    ['en', 1, '1 device selected'],
    ['en', 2, '2 devices selected'],
  ] as const)('%s, %i', (locale, n, expected) => {
    i18n.global.locale.value = locale
    expect(t('devices.selection.count', { n })).toBe(expected)
  })

  // Recette du 9/12, écart J : « 1 invitation en attente », pas « 1 invitations en attente ».
  it.each([
    ['fr', 1, 4, 'Aidalinfo · 4 membres · 1 invitation en attente'],
    ['fr', 2, 1, 'Aidalinfo · 1 membre · 2 invitations en attente'],
    ['en', 1, 4, 'Aidalinfo · 4 members · 1 pending invitation'],
  ] as const)('sous-titre des Utilisateurs, %s, %i invitation(s), %i membre(s)', (locale, invitations, members, expected) => {
    i18n.global.locale.value = locale
    expect(t('users.subtitle', {
      organization: 'Aidalinfo',
      members: t('users.membersCount', { n: members }, members),
      invitations: t('users.invitationsCount', { n: invitations }, invitations),
    })).toBe(expected)
  })

  it('nombre mis en forme à part : la forme suit le nombre passé en troisième argument', () => {
    i18n.global.locale.value = 'fr'
    expect(t('server.services.outdatedDetail', { count: '1' }, 1)).toBe('1 appareil sur une autre version que la dernière publiée')
    expect(t('server.services.outdatedDetail', { count: '1 200' }, 1200)).toBe('1 200 appareils sur une autre version que la dernière publiée')
  })
})
