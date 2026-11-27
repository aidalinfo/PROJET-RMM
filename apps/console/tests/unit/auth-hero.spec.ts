// @vitest-environment happy-dom
// Scène 3D de la page de connexion (app/utils/auth-hero.ts) : logique pure (dessin déterministe, états,
// accélération) et scène réelle three.js avec un faux rendu WebGL (fondu, mouvement réduit, couleurs,
// libération complète au démontage).
import * as THREE from 'three'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  activeIndices,
  createHeroScene,
  easeOutCubic,
  HERO_NODE_COUNT,
  HERO_RADIUS,
  HERO_SEED,
  type HeroDeps,
  type HeroRenderer,
  layoutNodes,
  REDUCED_MOTION_FACTOR,
  seededRandom,
  stateFor,
} from '../../app/utils/auth-hero'

describe('logique pure', () => {
  it('le générateur reproduit la suite de Park et Miller de la maquette (graine 7)', () => {
    const rnd = seededRandom(7)
    expect(rnd()).toBeCloseTo(117649 / 2147483647, 15)
    expect(rnd()).toBeCloseTo(((117649 * 16807) % 2147483647) / 2147483647, 15)
    const again = seededRandom(7)
    expect([again(), again()]).toEqual([117649 / 2147483647, ((117649 * 16807) % 2147483647) / 2147483647])
  })

  it('le placement est déterministe : même graine, même dessin', () => {
    const a = layoutNodes(seededRandom(HERO_SEED))
    const b = layoutNodes(seededRandom(HERO_SEED))
    expect(a).toEqual(b)
    expect(a).toHaveLength(HERO_NODE_COUNT)
    expect(layoutNodes(seededRandom(8))).not.toEqual(a)
  })

  it('les nœuds suivent une spirale de Fibonacci sur une sphère au rayon bruité', () => {
    const nodes = layoutNodes(seededRandom(HERO_SEED))
    // Premier nœud au pôle nord, dernier au pôle sud.
    expect(nodes[0]?.p[0]).toBeCloseTo(0, 12)
    expect(nodes[0]?.p[1]).toBeCloseTo(HERO_RADIUS * (0.86 + (117649 / 2147483647) * 0.28), 10)
    expect(nodes.at(-1)?.p[1]).toBeLessThan(0)
    for (const node of nodes) {
      const r = Math.hypot(...node.p)
      expect(r).toBeGreaterThanOrEqual(HERO_RADIUS * 0.86 - 1e-9)
      expect(r).toBeLessThanOrEqual(HERO_RADIUS * 1.14 + 1e-9)
      expect(Math.hypot(...node.n)).toBeCloseTo(0.66, 10)
      expect(node.size).toBeGreaterThanOrEqual(0.8)
      expect(node.size).toBeLessThan(1.4)
    }
  })

  it('les états sont tirés dans l’ordre de la maquette (rayon, état, taille)', () => {
    const replay = seededRandom(HERO_SEED)
    const nodes = layoutNodes(seededRandom(HERO_SEED))
    for (const node of nodes) {
      replay()
      expect(node.state).toBe(stateFor(replay()))
      replay()
    }
  })

  it('répartition des états de la graine 7 : 83 en ligne, 9 en alerte, 28 hors ligne', () => {
    const nodes = layoutNodes(seededRandom(HERO_SEED))
    const count = (s: string) => nodes.filter((n) => n.state === s).length
    expect({ on: count('on'), warn: count('warn'), off: count('off') }).toEqual({ on: 83, warn: 9, off: 28 })
    expect(activeIndices(nodes)).toHaveLength(92)
    expect(activeIndices(nodes).every((i) => nodes[i]?.state !== 'off')).toBe(true)
  })

  it('seuils des états : 8 % alerte, 24 % hors ligne', () => {
    expect(stateFor(0)).toBe('warn')
    expect(stateFor(0.0799)).toBe('warn')
    expect(stateFor(0.08)).toBe('off')
    expect(stateFor(0.3199)).toBe('off')
    expect(stateFor(0.32)).toBe('on')
    expect(stateFor(0.999)).toBe('on')
  })

  it('accélération cubique : bornée, croissante, décroissante en vitesse', () => {
    expect(easeOutCubic(0)).toBe(0)
    expect(easeOutCubic(1)).toBe(1)
    expect(easeOutCubic(-1)).toBe(0)
    expect(easeOutCubic(3)).toBe(1)
    expect(easeOutCubic(0.5)).toBeCloseTo(0.875, 12)
    let prev = 0
    for (let x = 0.05; x <= 1; x += 0.05) {
      const v = easeOutCubic(x)
      expect(v).toBeGreaterThan(prev)
      prev = v
    }
  })
})

class FakeResizeObserver {
  static instances: FakeResizeObserver[] = []
  observed: Element[] = []
  disconnected = false
  constructor(readonly cb: ResizeObserverCallback) {
    FakeResizeObserver.instances.push(this)
  }
  observe(el: Element) {
    this.observed.push(el)
  }
  unobserve() {}
  disconnect() {
    this.disconnected = true
  }
}

function fakeRenderer() {
  const scenes: THREE.Scene[] = []
  const renderer: HeroRenderer & { scenes: THREE.Scene[]; disposed: number } = {
    domElement: document.createElement('canvas'),
    scenes,
    disposed: 0,
    setPixelRatio: vi.fn(),
    setSize: vi.fn(),
    render(scene) {
      scenes.push(scene)
    },
    dispose() {
      this.disposed++
    },
  }
  return renderer
}

function frameClock() {
  let next = 1
  const pending = new Map<number, (now: number) => void>()
  const cancelled: number[] = []
  return {
    pending,
    cancelled,
    get lastId() {
      return next - 1
    },
    request: (cb: (now: number) => void) => {
      const id = next++
      pending.set(id, cb)
      return id
    },
    cancel: (id: number) => {
      cancelled.push(id)
      pending.delete(id)
    },
    /** Joue la frame en attente à l'instant `now` (ms). */
    tick(now: number) {
      const entries = [...pending.entries()]
      pending.clear()
      for (const [, cb] of entries) cb(now)
    },
  }
}

function setup(overrides: Partial<HeroDeps> = {}) {
  const parent = document.createElement('div')
  const el = document.createElement('div')
  parent.appendChild(el)
  document.body.appendChild(parent)
  const renderer = fakeRenderer()
  const clock = frameClock()
  const deps: HeroDeps = {
    createRenderer: () => renderer,
    requestFrame: clock.request,
    cancelFrame: clock.cancel,
    now: () => 0,
    reducedMotion: false,
    devicePixelRatio: 3,
    ...overrides,
  }
  const handle = createHeroScene(THREE, el, deps)
  return { parent, el, renderer, clock, handle }
}

function find<T extends THREE.Object3D>(scene: THREE.Scene, ctor: abstract new (...args: never[]) => T): T {
  let found: T | undefined
  scene.traverse((o) => {
    if (!found && o instanceof ctor) found = o
  })
  if (!found) throw new Error(`objet ${ctor.name} absent de la scène`)
  return found
}

describe('scène three.js avec un faux rendu', () => {
  beforeEach(() => {
    FakeResizeObserver.instances = []
    vi.stubGlobal('ResizeObserver', FakeResizeObserver)
  })
  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
    document.body.innerHTML = ''
  })

  it('monte le canevas, borne la densité de pixels et observe la taille', () => {
    const { el, renderer, handle } = setup()
    expect(el.contains(renderer.domElement)).toBe(true)
    expect(renderer.setPixelRatio).toHaveBeenCalledWith(2)
    expect(FakeResizeObserver.instances[0]?.observed).toEqual([el])
    handle.dispose()
  })

  it('compose la scène de la maquette : 120 nœuds, liens actifs, moyeu, deux anneaux, satellites, particules', () => {
    const { renderer, clock, handle } = setup()
    clock.tick(0)
    const scene = renderer.scenes[0] as THREE.Scene
    expect(find(scene, THREE.InstancedMesh).count).toBe(120)
    const lines = find(scene, THREE.LineSegments)
    // Deux sommets par lien actif ; les LineLoop des anneaux sont des Line, pas des LineSegments.
    expect(lines.geometry.getAttribute('position').count).toBe(92 * 2)
    const loops: THREE.LineLoop[] = []
    const icos: THREE.Mesh[] = []
    scene.traverse((o) => {
      if (o instanceof THREE.LineLoop) loops.push(o)
      if (o instanceof THREE.Mesh && o.geometry instanceof THREE.IcosahedronGeometry) icos.push(o)
    })
    expect(loops).toHaveLength(2)
    expect(loops.map((l) => l.children.length)).toEqual([1, 1])
    expect(icos).toHaveLength(2)
    expect(icos.some((m) => (m.material as THREE.MeshBasicMaterial).wireframe)).toBe(true)
    expect(find(scene, THREE.Points).geometry.getAttribute('position').count).toBe(40)
    handle.dispose()
  })

  it('entre en fondu sur 1,6 s puis reste opaque', () => {
    const { renderer, clock, handle } = setup()
    clock.tick(0)
    const scene = renderer.scenes[0] as THREE.Scene
    const nodeMat = find(scene, THREE.InstancedMesh).material as THREE.MeshBasicMaterial
    expect(nodeMat.opacity).toBe(0)
    clock.tick(800)
    expect(nodeMat.opacity).toBeCloseTo(easeOutCubic(0.5), 10)
    clock.tick(1600)
    expect(nodeMat.opacity).toBe(1)
    clock.tick(5000)
    expect(nodeMat.opacity).toBe(1)
    handle.dispose()
  })

  it('les particules voyagent le long des liens', () => {
    const { renderer, clock, handle } = setup()
    clock.tick(0)
    const points = find(renderer.scenes[0] as THREE.Scene, THREE.Points)
    const before = Array.from(points.geometry.getAttribute('position').array)
    clock.tick(40)
    const after = Array.from(points.geometry.getAttribute('position').array)
    expect(after).not.toEqual(before)
    // Chaque particule reste entre le moyeu (0,66) et la sphère (≤ 1,14 R).
    for (let i = 0; i < after.length; i += 3) {
      const r = Math.hypot(after[i] ?? 0, after[i + 1] ?? 0, after[i + 2] ?? 0)
      expect(r).toBeGreaterThanOrEqual(0.66 - 1e-6)
      expect(r).toBeLessThanOrEqual(HERO_RADIUS * 1.14 + 1e-6)
    }
    handle.dispose()
  })

  it('mouvement réduit : la rotation ralentit d’un facteur 0,15 sans s’arrêter', () => {
    const spinAfterOneFrame = (reducedMotion: boolean) => {
      const { renderer, clock, handle } = setup({ reducedMotion })
      clock.tick(0)
      clock.tick(50)
      const scene = renderer.scenes[0] as THREE.Scene
      const spin = find(scene, THREE.InstancedMesh).parent as THREE.Object3D
      const y = spin.rotation.y
      handle.dispose()
      return y
    }
    const normal = spinAfterOneFrame(false)
    const reduced = spinAfterOneFrame(true)
    expect(normal).toBeCloseTo(0.05 * 0.12, 10)
    expect(reduced).toBeGreaterThan(0)
    expect(reduced).toBeCloseTo(normal * REDUCED_MOTION_FACTOR, 10)
  })

  it('suit le pointeur (parallaxe) et revient au centre quand il sort', () => {
    const { parent, renderer, clock, handle } = setup()
    vi.spyOn(parent, 'getBoundingClientRect').mockReturnValue({ left: 0, top: 0, width: 200, height: 100, right: 200, bottom: 100, x: 0, y: 0, toJSON: () => ({}) })
    parent.dispatchEvent(new PointerEvent('pointermove', { clientX: 200, clientY: 100 }))
    clock.tick(0)
    const root = (renderer.scenes[0] as THREE.Scene).children[0] as THREE.Object3D
    expect(root.rotation.y).toBeGreaterThan(0)
    expect(root.rotation.x).toBeGreaterThan(0)
    parent.dispatchEvent(new PointerEvent('pointerleave'))
    for (let t = 16; t < 5000; t += 16) clock.tick(t)
    expect(Math.abs(root.rotation.y)).toBeLessThan(1e-3)
    handle.dispose()
  })

  it('recolore les nœuds quand les jetons du thème changent', () => {
    let accent: [number, number, number] = [1, 0, 0]
    const { renderer, clock, handle } = setup({ readColor: (name) => (name === '--accent' ? accent : null) })
    clock.tick(0)
    const scene = renderer.scenes[0] as THREE.Scene
    const inst = find(scene, THREE.InstancedMesh)
    const nodes = layoutNodes(seededRandom(HERO_SEED))
    const onIndex = nodes.findIndex((n) => n.state === 'on')
    const c = new THREE.Color()
    inst.getColorAt(onIndex, c)
    expect(c.getHex(THREE.SRGBColorSpace)).toBe(0xff0000)
    accent = [0, 0, 1]
    handle.recolor()
    inst.getColorAt(onIndex, c)
    expect(c.getHex(THREE.SRGBColorSpace)).toBe(0x0000ff)
    expect((find(scene, THREE.LineSegments).material as THREE.LineBasicMaterial).color.getHex(THREE.SRGBColorSpace)).toBe(0x0000ff)
    handle.dispose()
  })

  it('libère tout au démontage : frame annulée, observateur, écouteurs, géométries, matériaux, texture, rendu', () => {
    const geoDispose = vi.spyOn(THREE.BufferGeometry.prototype, 'dispose')
    const matDispose = vi.spyOn(THREE.Material.prototype, 'dispose')
    const texDispose = vi.spyOn(THREE.Texture.prototype, 'dispose')
    const { parent, el, renderer, clock, handle } = setup()
    const removed = vi.spyOn(parent, 'removeEventListener')
    clock.tick(0)
    clock.tick(16)
    const lastFrame = clock.lastId
    expect(clock.pending.has(lastFrame)).toBe(true)

    handle.dispose()

    expect(clock.cancelled).toEqual([lastFrame])
    expect(clock.pending.size).toBe(0)
    expect(FakeResizeObserver.instances[0]?.disconnected).toBe(true)
    expect(removed.mock.calls.map((c) => c[0]).sort()).toEqual(['pointerleave', 'pointermove'])
    // 8 géométries (nœud, liens, moyeu ×2, anneaux ×2, satellite, particules), 7 matériaux, 1 texture.
    expect(geoDispose).toHaveBeenCalledTimes(8)
    expect(matDispose).toHaveBeenCalledTimes(7)
    expect(texDispose).toHaveBeenCalledTimes(1)
    expect(renderer.disposed).toBe(1)
    expect(el.contains(renderer.domElement)).toBe(false)

    // Second appel sans effet (démontage répété).
    handle.dispose()
    expect(renderer.disposed).toBe(1)
    expect(geoDispose).toHaveBeenCalledTimes(8)
  })
})
