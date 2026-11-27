// @vitest-environment happy-dom
// Composant AuthHero (fond de la page de connexion) : repli statique sans WebGL ou si la scène échoue,
// scène montée avec WebGL, recoloration au changement de thème, libération au démontage.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import AuthHero from '../../app/components/AuthHero.client.vue'
import { fakeApi } from './support/fake-api'
import { missingKeys, mountWith, settle } from './support/mount'

const scene = vi.hoisted(() => ({
  create: vi.fn(),
  recolor: vi.fn(),
  dispose: vi.fn(),
}))

vi.mock('../../app/utils/auth-hero', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../app/utils/auth-hero')>()
  return { ...actual, createHeroScene: scene.create }
})

function stubWebgl(available: boolean) {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(((kind: string) =>
    available && kind.startsWith('webgl') ? ({} as RenderingContext) : null) as HTMLCanvasElement['getContext'])
}

describe('AuthHero', () => {
  beforeEach(() => {
    missingKeys.length = 0
    scene.create.mockReset()
    scene.recolor.mockReset()
    scene.dispose.mockReset()
    scene.create.mockImplementation(() => ({ recolor: scene.recolor, dispose: scene.dispose }))
    vi.spyOn(console, 'warn').mockImplementation(() => {})
  })
  afterEach(() => {
    vi.restoreAllMocks()
    document.body.innerHTML = ''
    document.documentElement.className = ''
  })

  it('sans WebGL : affiche le dessin statique et ne démarre pas la scène', async () => {
    stubWebgl(false)
    const wrapper = mountWith(AuthHero, fakeApi([]))
    await settle()
    expect(wrapper.find('[data-test="auth-hero-fallback"]').exists()).toBe(true)
    expect(wrapper.findAll('[data-test="auth-hero-fallback"] circle').length).toBeGreaterThan(40)
    expect(scene.create).not.toHaveBeenCalled()
    wrapper.unmount()
    expect(scene.dispose).not.toHaveBeenCalled()
    expect(missingKeys).toEqual([])
  })

  it('scène qui échoue au démarrage : repli statique, aucune fuite', async () => {
    stubWebgl(true)
    scene.create.mockImplementation(() => {
      throw new Error('contexte WebGL perdu')
    })
    const wrapper = mountWith(AuthHero, fakeApi([]))
    await settle()
    expect(scene.create).toHaveBeenCalledTimes(1)
    expect(wrapper.find('[data-test="auth-hero-fallback"]').exists()).toBe(true)
    expect(console.warn).toHaveBeenCalled()
    wrapper.unmount()
  })

  it('avec WebGL : monte la scène dans le panneau, recolore au changement de thème, libère au démontage', async () => {
    stubWebgl(true)
    const wrapper = mountWith(AuthHero, fakeApi([]))
    await settle()
    expect(scene.create).toHaveBeenCalledTimes(1)
    const [three, el, deps] = scene.create.mock.calls[0] as [{ WebGLRenderer: unknown }, HTMLElement, { reducedMotion: boolean; requestFrame: unknown }]
    expect(typeof three.WebGLRenderer).toBe('function')
    expect(el).toBe(wrapper.find('[data-test="auth-hero"]').element)
    expect(typeof deps.requestFrame).toBe('function')
    expect(wrapper.find('[data-test="auth-hero-fallback"]').exists()).toBe(false)

    document.documentElement.classList.add('dark')
    await settle()
    expect(scene.recolor).toHaveBeenCalled()

    wrapper.unmount()
    expect(scene.dispose).toHaveBeenCalledTimes(1)
    // Plus de recoloration après le démontage : l'observateur du thème est retiré.
    scene.recolor.mockClear()
    document.documentElement.classList.remove('dark')
    await settle()
    expect(scene.recolor).not.toHaveBeenCalled()
  })

  it('démonté avant la fin du chargement : la scène n’est jamais créée', async () => {
    stubWebgl(true)
    const wrapper = mountWith(AuthHero, fakeApi([]))
    wrapper.unmount()
    await settle()
    expect(scene.create).not.toHaveBeenCalled()
  })
})
