// @vitest-environment happy-dom
// Composant AuthHero (fond de la page de connexion) : repli statique sans WebGL ou si la scène échoue,
// scène montée avec WebGL, recoloration au changement de thème, libération au démontage.
//
// Le composant charge `three` et la scène par import dynamique : le chargement prend un temps réel
// (transformation du module à la première demande) que quelques tours de boucle ne couvrent pas
// toujours. Les tests attendent donc l'événement lui-même (la scène créée, ou les modules chargés),
// jamais un nombre fixe de tours ; `three` est remplacé par une doublure (la scène l'est déjà) ; tout
// composant monté est démonté après chaque test, pour qu'un chargement en retard ne déborde pas sur
// le test suivant.
import type { VueWrapper } from '@vue/test-utils'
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
vi.mock('three', () => ({ WebGLRenderer: class {} }))

const mounted: VueWrapper[] = []
function mountHero(): VueWrapper {
  const wrapper = mountWith(AuthHero, fakeApi([])) as VueWrapper
  mounted.push(wrapper)
  return wrapper
}

/** Attend que les modules chargés à la demande par le composant le soient, puis que la suite passe. */
async function modulesLoaded() {
  await Promise.all([import('three'), import('../../app/utils/auth-hero')])
  await settle()
}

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
    for (const wrapper of mounted.splice(0)) if (!wrapper.vm.$.isUnmounted) wrapper.unmount()
    vi.restoreAllMocks()
    document.body.innerHTML = ''
    document.documentElement.className = ''
  })

  it('sans WebGL : affiche le dessin statique et ne démarre pas la scène', async () => {
    stubWebgl(false)
    const wrapper = mountHero()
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
    const wrapper = mountHero()
    await vi.waitFor(() => expect(wrapper.find('[data-test="auth-hero-fallback"]').exists()).toBe(true))
    expect(scene.create).toHaveBeenCalledTimes(1)
    expect(console.warn).toHaveBeenCalled()
    wrapper.unmount()
  })

  it('avec WebGL : monte la scène dans le panneau, recolore au changement de thème, libère au démontage', async () => {
    stubWebgl(true)
    const wrapper = mountHero()
    await vi.waitFor(() => expect(scene.create).toHaveBeenCalledTimes(1))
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
    const wrapper = mountHero()
    wrapper.unmount()
    await modulesLoaded()
    expect(scene.create).not.toHaveBeenCalled()
  })
})
