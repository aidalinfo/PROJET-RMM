// @vitest-environment happy-dom
// Navigation de la barre latérale : une entrée livrée est un seul lien, sans mention « Bientôt » ; une
// entrée non livrée est un seul élément désactivé « Bientôt » ; les sous-entrées n'apparaissent que
// sous l'entrée active. (Recette : chaque lien était suivi d'une copie grisée « Bientôt ».)
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import SidebarNav, { type SidebarNavEntry } from '../../app/components/SidebarNav.vue'
import { fakeApi } from './support/fake-api'
import { missingKeys, mountWith } from './support/mount'

function entries(packagesActive: boolean): SidebarNavEntry[] {
  return [
    { key: 'devices', icon: 'devices', to: '/devices', active: !packagesActive },
    {
      key: 'packages',
      icon: 'deployed-code',
      to: '/packages',
      active: packagesActive,
      children: [
        { key: 'deployments', to: '/deployments', active: false },
        { key: 'maintenance', to: '/maintenance-windows', active: false },
      ],
    },
    { key: 'server', icon: 'dns', active: false },
  ]
}

beforeEach(() => {
  missingKeys.length = 0
  document.body.innerHTML = ''
})
afterEach(() => {
  expect(missingKeys).toEqual([])
})

describe('SidebarNav', () => {
  it('une entrée avec destination : un seul lien, sans « Bientôt »', () => {
    const w = mountWith(SidebarNav, fakeApi([]), { items: entries(false) })
    const devices = w.findAll('[data-test="nav-devices"]')
    expect(devices).toHaveLength(1)
    expect(devices[0]?.element.tagName).toBe('A')
    expect(devices[0]?.attributes('href')).toBe('/devices')
    expect(devices[0]?.attributes('aria-disabled')).toBeUndefined()
    expect(devices[0]?.attributes('aria-current')).toBe('page')
    expect(w.findAll('[data-test="nav-packages"]')).toHaveLength(1)
    // Un seul élément par entrée, dans l'ordre : aucune copie grisée.
    expect(w.findAll('nav > *').map((n) => n.attributes('data-test'))).toEqual(['nav-devices', 'nav-packages', 'nav-server'])
    // « Bientôt » n'apparaît qu'une fois : pour l'entrée sans destination.
    expect(w.findAll('[data-test="nav-soon"]')).toHaveLength(1)
    expect(w.findAll('a').every((a) => !a.text().includes('Bientôt'))).toBe(true)
  })

  it('une entrée sans destination : un seul élément désactivé « Bientôt »', () => {
    const w = mountWith(SidebarNav, fakeApi([]), { items: entries(false) })
    const server = w.findAll('[data-test="nav-server"]')
    expect(server).toHaveLength(1)
    expect(server[0]?.element.tagName).toBe('SPAN')
    expect(server[0]?.attributes('aria-disabled')).toBe('true')
    expect(server[0]?.attributes('title')).toBe('Disponible avec un prochain lot')
    expect(server[0]?.text()).toContain('Serveur')
    expect(server[0]?.get('[data-test="nav-soon"]').text()).toBe('Bientôt')
  })

  it('sous-entrées affichées seulement sous l’entrée active', () => {
    const closed = mountWith(SidebarNav, fakeApi([]), { items: entries(false) })
    expect(closed.find('[data-test="nav-deployments"]').exists()).toBe(false)
    expect(closed.find('[data-test="nav-maintenance"]').exists()).toBe(false)

    const open = mountWith(SidebarNav, fakeApi([]), { items: entries(true) })
    expect(open.get('[data-test="nav-deployments"]').attributes('href')).toBe('/deployments')
    expect(open.get('[data-test="nav-maintenance"]').attributes('href')).toBe('/maintenance-windows')
    expect(open.findAll('nav > *').map((n) => n.attributes('data-test'))).toEqual(['nav-devices', 'nav-packages', 'nav-deployments', 'nav-maintenance', 'nav-server'])
    expect(open.findAll('[data-test="nav-soon"]')).toHaveLength(1)
  })

  it('compteur : pastille avec son libellé si au moins une demande, rien à zéro', () => {
    const items = (count: number): SidebarNavEntry[] => [
      { key: 'aiActions', icon: 'smart-toy', to: '/ai-actions', active: false, badge: { count, label: `${count} demandes en attente de votre validation` } },
    ]
    const some = mountWith(SidebarNav, fakeApi([]), { items: items(3) })
    const badge = some.get('[data-test="nav-aiActions-badge"]')
    expect(badge.text()).toBe('3')
    expect(badge.attributes('aria-label')).toBe('3 demandes en attente de votre validation')
    expect(some.get('[data-test="nav-aiActions"]').text()).toContain('Actions des agents IA')
    const none = mountWith(SidebarNav, fakeApi([]), { items: items(0) })
    expect(none.find('[data-test="nav-aiActions-badge"]').exists()).toBe(false)
  })

  it('demandes d’aide : pastille « attention » avec l’icône d’aide, pas un nombre d’appareils (#202)', () => {
    const w = mountWith(SidebarNav, fakeApi([]), {
      items: [{ key: 'devices', icon: 'devices', to: '/devices', active: false, badge: { count: 11, label: '11 demandes d’aide en attente', tone: 'warn', icon: 'help' } }],
    })
    const badge = w.get('[data-test="nav-devices-badge"]')
    expect(badge.text()).toBe('11')
    expect(badge.attributes('data-tone')).toBe('warn')
    expect(badge.classes()).toEqual(expect.arrayContaining(['bg-(--warn-soft)', 'text-(--warn)']))
    expect(badge.attributes('title')).toBe('11 demandes d’aide en attente')
    expect(badge.find('rmm-icon-stub').attributes('name')).toBe('help')
    // La pastille des actions IA garde sa couleur de repère.
    const ai = mountWith(SidebarNav, fakeApi([]), { items: [{ key: 'aiActions', icon: 'smart-toy', to: '/ai-actions', active: false, badge: { count: 2, label: '2 demandes' } }] })
    expect(ai.get('[data-test="nav-aiActions-badge"]').classes()).toContain('bg-(--side-mark)')
    expect(ai.find('[data-test="nav-aiActions-badge"] rmm-icon-stub').exists()).toBe(false)
  })

  it('« Bientôt » au minimum de l’échelle de texte, 11 px (#127)', () => {
    const w = mountWith(SidebarNav, fakeApi([]), { items: entries(false) })
    expect(w.get('[data-test="nav-soon"]').classes()).toContain('text-caption')
  })

  it('en anglais', () => {
    const w = mountWith(SidebarNav, fakeApi([]), { items: entries(false) }, 'en')
    expect(w.get('[data-test="nav-soon"]').text()).toBe('Soon')
  })

  it('un libellé tient sur une ligne, entier au survol (recette du 9/12, écart M)', () => {
    const w = mountWith(SidebarNav, fakeApi([]), { items: [{ key: 'aiActions', icon: 'smart-toy', to: '/ai-actions', active: true, badge: { count: 1, label: '1 demande' } }] })
    const label = w.get('[data-test=nav-label]')
    expect(label.classes()).toEqual(expect.arrayContaining(['whitespace-nowrap', 'truncate', 'min-w-0']))
    expect(label.attributes('title')).toBe('Actions des agents IA')
  })
})
