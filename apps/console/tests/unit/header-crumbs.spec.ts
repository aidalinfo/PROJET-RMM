// @vitest-environment happy-dom
// Fil d'Ariane de l'en-tête (#202) : « Cabinet Morel › Appareils › PC-COMPTA-02 », maillons intermédiaires
// cliquables, dernier maillon courant ; au téléphone, un retour vers le maillon cliquable le plus proche
// remplace le lien « Retour » des pages.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import HeaderCrumbs from '../../app/components/HeaderCrumbs.vue'
import { fakeApi } from './support/fake-api'
import { missingKeys, mountWith } from './support/mount'

beforeEach(() => {
  missingKeys.length = 0
  document.body.innerHTML = ''
})
afterEach(() => {
  expect(missingKeys).toEqual([])
})

const ITEMS = [{ label: 'Cabinet Morel' }, { label: 'Appareils', to: '/devices' }, { label: 'PC-COMPTA-02' }]

describe('HeaderCrumbs', () => {
  it('organisation, rubrique cliquable, appareil courant', () => {
    const w = mountWith(HeaderCrumbs, fakeApi([]), { items: ITEMS })
    const crumbs = w.findAll('[data-test="crumb"]')
    expect(crumbs.map((c) => c.text())).toEqual(['Cabinet Morel', 'Appareils', 'PC-COMPTA-02'])
    expect(crumbs[0]?.find('a').exists()).toBe(false)
    expect(crumbs[1]?.get('a').attributes('href')).toBe('/devices')
    expect(crumbs[2]?.get('[aria-current="page"]').text()).toBe('PC-COMPTA-02')
    expect(w.get('nav').attributes('aria-label')).toBe('Fil d’Ariane')
  })

  it('au téléphone : seul le dernier maillon, précédé d’un retour vers « Appareils »', () => {
    const w = mountWith(HeaderCrumbs, fakeApi([]), { items: ITEMS })
    const crumbs = w.findAll('[data-test="crumb"]')
    expect(crumbs.map((c) => c.classes().includes('max-[639px]:hidden'))).toEqual([true, true, false])
    const back = w.get('[data-test="crumb-back"]')
    expect(back.attributes('href')).toBe('/devices')
    expect(back.attributes('aria-label')).toBe('Retour à Appareils')
    expect(back.classes()).toContain('min-[640px]:hidden')
    expect(back.classes()).toContain('size-11')
  })

  it('sans maillon cliquable : pas de retour', () => {
    const w = mountWith(HeaderCrumbs, fakeApi([]), { items: [{ label: 'Cabinet Morel' }, { label: 'Appareils' }] })
    expect(w.find('[data-test="crumb-back"]').exists()).toBe(false)
  })

  it('en anglais', () => {
    const w = mountWith(HeaderCrumbs, fakeApi([]), { items: ITEMS }, 'en')
    expect(w.get('[data-test="crumb-back"]').attributes('aria-label')).toBe('Back to Appareils')
  })
})
