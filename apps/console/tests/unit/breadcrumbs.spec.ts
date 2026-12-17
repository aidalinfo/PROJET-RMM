// Fil d'Ariane de l'en-tête (#202) : nom de l'organisation en tête sur les rubriques d'une organisation.
import { describe, expect, it } from 'vitest'

import { headerCrumbs, isOrgScoped } from '../../app/utils/breadcrumbs'

const t = (key: string) => ({ 'nav.devices': 'Appareils', 'nav.server': 'Serveur', 'nav.settings': 'Paramètres' })[key] ?? key

describe('fil d’Ariane de l’en-tête', () => {
  it('fiche appareil : organisation, Appareils cliquable, nom de l’appareil', () => {
    expect(headerCrumbs([{ key: 'nav.devices', to: '/devices' }, { text: 'PC-COMPTA-02' }], '/devices/abc/updates', 'Cabinet Morel', t)).toEqual([
      { label: 'Cabinet Morel' },
      { label: 'Appareils', to: '/devices' },
      { label: 'PC-COMPTA-02', to: undefined },
    ])
  })

  it('clés simples traduites', () => {
    expect(headerCrumbs(['nav.devices'], '/devices', 'Cabinet Morel', t)).toEqual([{ label: 'Cabinet Morel' }, { label: 'Appareils' }])
  })

  it('pas d’organisation sur le serveur, les réglages ni l’aide', () => {
    expect(headerCrumbs(['nav.server'], '/server', 'Cabinet Morel', t)).toEqual([{ label: 'Serveur' }])
    expect(headerCrumbs(['nav.settings'], '/settings/profile', 'Cabinet Morel', t)).toEqual([{ label: 'Paramètres' }])
    expect(isOrgScoped('/help/demarrer')).toBe(false)
  })

  it('organisation inconnue ou fil vide : rien d’ajouté', () => {
    expect(headerCrumbs(['nav.devices'], '/devices', null, t)).toEqual([{ label: 'Appareils' }])
    expect(headerCrumbs([], '/devices', 'Cabinet Morel', t)).toEqual([])
  })

  it('rubriques d’une organisation, sans confondre un préfixe', () => {
    for (const path of ['/devices', '/devices/x', '/audit', '/deployments/1', '/users', '/scheduled-tasks/new']) expect(isOrgScoped(path), path).toBe(true)
    expect(isOrgScoped('/devicesx')).toBe(false)
  })
})
