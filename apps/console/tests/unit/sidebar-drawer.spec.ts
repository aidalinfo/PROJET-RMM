// @vitest-environment happy-dom
// Tiroir de la barre latérale (version téléphone, #125) : sous 960 px la barre est fermée hors de l'écran
// et invisible (hors de l'ordre de tabulation) ; ouverte, un voile la double et Échap, le voile ou le bouton
// Fermer (44 px) la referment. Les classes `min-[960px]:` la gardent fixe au bureau.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { nextTick } from 'vue'

import SidebarDrawer from '../../app/components/SidebarDrawer.vue'
import { fakeApi } from './support/fake-api'
import { missingKeys, mountWith } from './support/mount'

beforeEach(() => {
  missingKeys.length = 0
  document.body.innerHTML = ''
  document.documentElement.style.overflow = ''
})
afterEach(() => {
  expect(missingKeys).toEqual([])
})

function closes(w: ReturnType<typeof mountWith>): boolean {
  return (w.emitted('update:open') ?? []).some((args) => args[0] === false)
}

describe('SidebarDrawer', () => {
  it('fermé : hors de l’écran et invisible au téléphone, fixe au bureau, sans voile', () => {
    const w = mountWith(SidebarDrawer, fakeApi([]), { open: false })
    const aside = w.get('[data-test="sidebar"]')
    expect(aside.attributes('id')).toBe('app-sidebar')
    expect(aside.classes()).toEqual(expect.arrayContaining(['-translate-x-full', 'invisible', 'min-[960px]:translate-x-0', 'min-[960px]:visible', 'min-[960px]:sticky']))
    expect(w.find('[data-test="drawer-backdrop"]').exists()).toBe(false)
  })

  it('ouvert : visible, voile, bouton Fermer de 44 px et page figée', async () => {
    const w = mountWith(SidebarDrawer, fakeApi([]), { open: false })
    await w.setProps({ open: true })
    await nextTick()
    const aside = w.get('[data-test="sidebar"]')
    expect(aside.classes()).toContain('translate-x-0')
    expect(aside.classes()).not.toContain('invisible')
    expect(w.find('[data-test="drawer-backdrop"]').exists()).toBe(true)
    const close = w.get('[data-test="drawer-close"]')
    expect(close.classes()).toContain('rmm-icon-btn')
    expect(close.attributes('aria-label')).toBe('Fermer le menu')
    expect(document.activeElement).toBe(close.element)
    expect(document.documentElement.style.overflow).toBe('hidden')
  })

  it('se referme par le bouton Fermer', async () => {
    const w = mountWith(SidebarDrawer, fakeApi([]), { open: true })
    await w.get('[data-test="drawer-close"]').trigger('click')
    expect(closes(w)).toBe(true)
  })

  it('se referme par le voile', async () => {
    const w = mountWith(SidebarDrawer, fakeApi([]), { open: true })
    await w.get('[data-test="drawer-backdrop"]').trigger('click')
    expect(closes(w)).toBe(true)
  })

  it('se referme par Échap', async () => {
    const w = mountWith(SidebarDrawer, fakeApi([]), { open: true })
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await nextTick()
    expect(closes(w)).toBe(true)
  })

  it('en anglais', () => {
    const w = mountWith(SidebarDrawer, fakeApi([]), { open: true }, 'en')
    expect(w.get('[data-test="drawer-close"]').attributes('aria-label')).toBe('Close menu')
  })
})
