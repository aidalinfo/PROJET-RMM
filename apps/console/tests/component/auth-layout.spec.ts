// Gabarit de connexion (issue #129, arbitrage du 8 décembre 2026) : sous 840 px, le panneau sombre est
// masqué et la scène 3D n'est pas montée (three.js n'est pas chargé) ; le logo reste au-dessus du
// formulaire. Au bureau, le panneau, la scène et l'accroche en `text-display` sont là.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h } from 'vue'

import AuthLayout from '~/layouts/auth.vue'

import { mount, resetApp, settle } from './helpers'

// Scène remplacée par une doublure : le test vérifie qu'elle est montée ou non, pas son dessin.
const HeroStub = defineComponent({ name: 'AuthHero', setup: () => () => h('div', { 'data-test': 'hero-stub' }) })

function setWidth(width: number) {
  ;(window as unknown as { happyDOM: { setViewport(v: { width: number; height: number }): void } }).happyDOM.setViewport({ width, height: 800 })
}

async function mountLayout() {
  const w = await mount(AuthLayout, { slots: { default: () => h('form', { 'data-test': 'form' }) }, global: { stubs: { AuthHero: HeroStub } } })
  await settle()
  return w
}

beforeEach(async () => {
  await resetApp()
})
afterEach(async () => {
  await resetApp()
  setWidth(1024)
})

describe('gabarit de connexion', () => {
  it('375 px : panneau masqué, scène 3D non montée, logo avant le formulaire', async () => {
    setWidth(375)
    const w = await mountLayout()
    expect(window.matchMedia('(min-width: 840px)').matches).toBe(false)
    expect(w.find('[data-test="hero-stub"]').exists()).toBe(false)
    expect(w.get('[data-test="auth-panel"]').classes()).toEqual(expect.arrayContaining(['hidden', 'min-[840px]:flex']))
    // Colonne du formulaire : le logo en premier, le formulaire ensuite.
    const column = w.get('[data-test="auth-panel"]').element.previousElementSibling!
    const form = column.querySelector('[data-test="form"]')!
    expect(form).not.toBeNull()
    expect(column.firstElementChild!.contains(form)).toBe(false)
    expect(column.firstElementChild!.compareDocumentPosition(form) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('1 280 px : panneau, scène 3D et accroche au jeton `display`', async () => {
    setWidth(1280)
    const w = await mountLayout()
    expect(w.find('[data-test="hero-stub"]').exists()).toBe(true)
    expect(w.get('[data-test="auth-panel"]').find('.text-display').exists()).toBe(true)
  })

  it('passage du bureau au téléphone : la scène est démontée', async () => {
    // happy-dom n'émet pas `change` sur un MediaQueryList au redimensionnement : requête simulée.
    let onChange: ((e: { matches: boolean }) => void) | null = null
    const spy = vi.spyOn(window, 'matchMedia').mockImplementation(((q: string) => ({
      matches: true,
      media: q,
      addEventListener: (_: string, cb: (e: { matches: boolean }) => void) => (onChange = cb),
      removeEventListener: () => {},
    })) as unknown as typeof window.matchMedia)
    const w = await mountLayout()
    expect(spy).toHaveBeenCalledWith('(min-width: 840px)')
    expect(w.find('[data-test="hero-stub"]').exists()).toBe(true)
    onChange!({ matches: false })
    await settle()
    expect(w.find('[data-test="hero-stub"]').exists()).toBe(false)
    spy.mockRestore()
  })
})
