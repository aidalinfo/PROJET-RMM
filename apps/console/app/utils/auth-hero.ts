// Scène 3D du panneau droit des écrans de connexion (maquette « Connexion », `initHero`) : un parc de
// postes en sphère autour d'un moyeu, des liens vers le centre et des particules qui voyagent dessus.
//
// Conception reprise de la maquette du commanditaire (maquette/Modernisation-MeshCentral.zip, permis),
// réécrite ici en TypeScript. `three` est reçu en paramètre (import dynamique dans `AuthHero.client.vue`) :
// ce module n'en importe que les types et ne pèse rien sur le reste de la console.
import type * as Three from 'three'

export type NodeState = 'on' | 'warn' | 'off'

export interface HeroNode {
  /** Position du nœud sur la sphère bruitée. */
  p: [number, number, number]
  /** Point d'attache du lien, à la surface du moyeu (rayon 0,66). */
  n: [number, number, number]
  state: NodeState
  size: number
}

/** Nombre de postes dessinés, rayon de la sphère et graine du dessin (identiques à la maquette). */
export const HERO_NODE_COUNT = 120
export const HERO_RADIUS = 2.7
export const HERO_SEED = 7
/** Durée du fondu d'entrée, en secondes. */
export const HERO_INTRO_SECONDS = 1.6
/** Facteur de vitesse quand l'utilisateur demande moins de mouvement (la maquette ralentit sans figer). */
export const REDUCED_MOTION_FACTOR = 0.15
const PARTICLE_COUNT = 40
const HUB_ATTACH = 0.66
const GOLDEN_ANGLE = 2.399963

/** Générateur pseudo-aléatoire de Park et Miller (multiplicateur 16807), celui de la maquette. */
export function seededRandom(seed: number): () => number {
  let s = seed
  return () => {
    s = (s * 16807) % 2147483647
    return s / 2147483647
  }
}

/** Accélération cubique décroissante, bornée à [0, 1]. */
export function easeOutCubic(x: number): number {
  const t = Math.min(1, Math.max(0, x))
  return 1 - Math.pow(1 - t, 3)
}

/** État d'un poste d'après un tirage : 8 % en alerte, 24 % hors ligne, le reste en ligne. */
export function stateFor(draw: number): NodeState {
  if (draw < 0.08) return 'warn'
  if (draw < 0.32) return 'off'
  return 'on'
}

/**
 * Nœuds en spirale de Fibonacci sur une sphère au rayon bruité. Les tirages se font dans l'ordre de la
 * maquette (rayon, état, taille) : même graine, même dessin.
 */
export function layoutNodes(rnd: () => number, count = HERO_NODE_COUNT, radius = HERO_RADIUS): HeroNode[] {
  const nodes: HeroNode[] = []
  for (let i = 0; i < count; i++) {
    const y = 1 - (i / (count - 1)) * 2
    const rr = Math.sqrt(1 - y * y)
    const th = i * GOLDEN_ANGLE
    const r = radius * (0.86 + rnd() * 0.28)
    const state = stateFor(rnd())
    const size = 0.8 + rnd() * 0.6
    const p: [number, number, number] = [Math.cos(th) * rr * r, y * r, Math.sin(th) * rr * r]
    const len = Math.hypot(p[0], p[1], p[2]) || 1
    const n: [number, number, number] = [(p[0] / len) * HUB_ATTACH, (p[1] / len) * HUB_ATTACH, (p[2] / len) * HUB_ATTACH]
    nodes.push({ p, n, state, size })
  }
  return nodes
}

/** Indices des nœuds reliés au moyeu (en ligne ou en alerte). */
export function activeIndices(nodes: HeroNode[]): number[] {
  return nodes.flatMap((node, i) => (node.state === 'off' ? [] : [i]))
}

export interface HeroRenderer {
  domElement: HTMLCanvasElement
  setPixelRatio(ratio: number): void
  setSize(width: number, height: number, updateStyle?: boolean): void
  render(scene: Three.Scene, camera: Three.Camera): void
  dispose(): void
}

export interface HeroDeps {
  createRenderer: () => HeroRenderer
  requestFrame: (cb: (now: number) => void) => number
  cancelFrame: (id: number) => void
  now: () => number
  reducedMotion: boolean
  devicePixelRatio: number
  /** Couleur d'un jeton CSS (valeur calculée sur l'élément hôte), en sRGB 0–1 ; `null` si illisible. */
  readColor?: (name: string) => [number, number, number] | null
}

export interface HeroHandle {
  recolor(): void
  dispose(): void
}

/**
 * Lit un jeton de couleur en passant par un canevas 2D : les jetons de la console sont en `oklch()`, que
 * `THREE.Color` ne sait pas analyser ; le navigateur, lui, le convertit en RGB.
 */
export function canvasColorReader(el: Element): (name: string) => [number, number, number] | null {
  const probe = document.createElement('canvas').getContext('2d', { willReadFrequently: true })
  return (name) => {
    const value = getComputedStyle(el).getPropertyValue(name).trim()
    if (!probe || !value) return null
    probe.clearRect(0, 0, 1, 1)
    probe.fillStyle = '#000'
    probe.fillStyle = value
    probe.fillRect(0, 0, 1, 1)
    const d = probe.getImageData(0, 0, 1, 1).data
    return [(d[0] ?? 0) / 255, (d[1] ?? 0) / 255, (d[2] ?? 0) / 255]
  }
}

/** Texture ronde et douce des particules ; sans contexte 2D, une texture vide (particules carrées). */
function glowTexture(THREE: typeof Three): Three.Texture {
  const cv = document.createElement('canvas')
  cv.width = cv.height = 64
  const cx = cv.getContext('2d')
  if (cx) {
    const gr = cx.createRadialGradient(32, 32, 0, 32, 32, 32)
    gr.addColorStop(0, 'rgba(255,255,255,1)')
    gr.addColorStop(0.35, 'rgba(255,255,255,.85)')
    gr.addColorStop(1, 'rgba(255,255,255,0)')
    cx.fillStyle = gr
    cx.fillRect(0, 0, 64, 64)
  }
  return new THREE.CanvasTexture(cv)
}

const FALLBACK_COLORS = { accent: '#3b6cf6', warn: '#c98a1b', dim: '#888888', text: '#ffffff', bg: '#202020' }

/**
 * Monte la scène dans `el` (positionné, plein cadre) et lance l'animation. `dispose()` libère tout :
 * boucle d'animation, observateur de taille, écouteurs, géométries, matériaux, texture et rendu.
 */
export function createHeroScene(THREE: typeof Three, el: HTMLElement, deps: HeroDeps): HeroHandle {
  const W = () => el.clientWidth || 600
  const H = () => el.clientHeight || 600

  const renderer = deps.createRenderer()
  renderer.setPixelRatio(Math.min(2, deps.devicePixelRatio || 1))
  renderer.setSize(W(), H(), false)
  renderer.domElement.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;display:block'
  el.appendChild(renderer.domElement)

  const scene = new THREE.Scene()
  const camera = new THREE.PerspectiveCamera(38, W() / H(), 0.1, 100)
  camera.position.set(0, 0, 10)
  const root = new THREE.Group()
  const tilt = new THREE.Group()
  const spin = new THREE.Group()
  scene.add(root)
  root.add(tilt)
  tilt.add(spin)
  tilt.rotation.set(0.38, 0, -0.14)

  const rnd = seededRandom(HERO_SEED)
  const nodes = layoutNodes(rnd)
  const geos: Three.BufferGeometry[] = []
  const mats: Three.Material[] = []
  const track = <G extends Three.BufferGeometry>(g: G): G => {
    geos.push(g)
    return g
  }
  const own = <M extends Three.Material>(m: M): M => {
    mats.push(m)
    return m
  }

  // Postes : une seule géométrie instanciée, une couleur par instance.
  const nodeGeo = track(new THREE.SphereGeometry(0.05, 12, 12))
  const nodeMat = own(new THREE.MeshBasicMaterial({ transparent: true }))
  const inst = new THREE.InstancedMesh(nodeGeo, nodeMat, nodes.length)
  const m4 = new THREE.Matrix4()
  const sc = new THREE.Vector3()
  const q = new THREE.Quaternion()
  const pos = new THREE.Vector3()
  nodes.forEach((node, i) => {
    sc.setScalar(node.size)
    m4.compose(pos.fromArray(node.p), q, sc)
    inst.setMatrixAt(i, m4)
  })
  spin.add(inst)

  // Liens des postes actifs vers le moyeu.
  const onIdx = activeIndices(nodes)
  const lp = new Float32Array(onIdx.length * 6)
  onIdx.forEach((i, k) => {
    const node = nodes[i] as HeroNode
    lp.set([...node.n, ...node.p], k * 6)
  })
  const lineGeo = track(new THREE.BufferGeometry())
  lineGeo.setAttribute('position', new THREE.BufferAttribute(lp, 3))
  const lineMat = own(new THREE.LineBasicMaterial({ transparent: true, opacity: 0 }))
  spin.add(new THREE.LineSegments(lineGeo, lineMat))

  // Moyeu : icosaèdre filaire et cœur qui pulse.
  const hub = new THREE.Group()
  tilt.add(hub)
  const hubWireGeo = track(new THREE.IcosahedronGeometry(0.62, 1))
  const hubCoreGeo = track(new THREE.IcosahedronGeometry(0.42, 3))
  const hubWireMat = own(new THREE.MeshBasicMaterial({ wireframe: true, transparent: true, opacity: 0 }))
  const hubCoreMat = own(new THREE.MeshBasicMaterial({ transparent: true, opacity: 0 }))
  const hubCore = new THREE.Mesh(hubCoreGeo, hubCoreMat)
  hub.add(new THREE.Mesh(hubWireGeo, hubWireMat), hubCore)

  // Deux anneaux inclinés, chacun avec son satellite.
  const ringMat = own(new THREE.LineBasicMaterial({ transparent: true, opacity: 0 }))
  const mkRing = (r: number, rx: number, rz: number) => {
    const points = new THREE.EllipseCurve(0, 0, r, r, 0, Math.PI * 2).getPoints(180).map((p) => new THREE.Vector3(p.x, 0, p.y))
    const ring = new THREE.LineLoop(track(new THREE.BufferGeometry().setFromPoints(points)), ringMat)
    ring.rotation.set(rx, 0, rz)
    tilt.add(ring)
    return ring
  }
  const rings = [mkRing(3.55, 0.25, 0.35), mkRing(4.15, -0.55, -0.4)] as const
  const satGeo = track(new THREE.SphereGeometry(0.07, 12, 12))
  const satMat = own(new THREE.MeshBasicMaterial({ transparent: true, opacity: 0 }))
  rings.forEach((ring, i) => {
    const sat = new THREE.Mesh(satGeo, satMat)
    sat.position.set(i ? 4.15 : 3.55, 0, 0)
    ring.add(sat)
  })

  // Particules lumineuses qui montent ou descendent le long des liens.
  const tex = glowTexture(THREE)
  const pick = (draw: number) => onIdx[Math.floor(draw * onIdx.length)] ?? 0
  const particles = Array.from({ length: PARTICLE_COUNT }, () => ({ n: pick(rnd()), t: rnd(), sp: 0.22 + rnd() * 0.35, up: rnd() < 0.5 }))
  const pPos = new Float32Array(PARTICLE_COUNT * 3)
  const pGeo = track(new THREE.BufferGeometry())
  const pAttr = new THREE.BufferAttribute(pPos, 3)
  pGeo.setAttribute('position', pAttr)
  const pMat = own(new THREE.PointsMaterial({ size: 0.2, map: tex, transparent: true, opacity: 0, depthWrite: false, sizeAttenuation: true }))
  spin.add(new THREE.Points(pGeo, pMat))

  const color = (name: string, fallback: string) => {
    const rgb = deps.readColor?.(name)
    return rgb ? new THREE.Color().setRGB(rgb[0], rgb[1], rgb[2], THREE.SRGBColorSpace) : new THREE.Color(fallback)
  }
  const recolor = () => {
    const c = {
      accent: color('--accent', FALLBACK_COLORS.accent),
      warn: color('--warn', FALLBACK_COLORS.warn),
      dim: color('--side-text-2', FALLBACK_COLORS.dim),
      text: color('--side-text', FALLBACK_COLORS.text),
      bg: color('--side-bg', FALLBACK_COLORS.bg),
    }
    const off = c.dim.clone().lerp(c.bg, 0.45)
    nodes.forEach((node, i) => inst.setColorAt(i, node.state === 'on' ? c.accent : node.state === 'warn' ? c.warn : off))
    if (inst.instanceColor) inst.instanceColor.needsUpdate = true
    lineMat.color.copy(c.accent)
    ringMat.color.copy(c.text)
    satMat.color.copy(c.accent)
    hubWireMat.color.copy(c.accent)
    hubCoreMat.color.copy(c.accent)
    pMat.color.copy(c.accent).lerp(c.text, 0.3)
  }
  recolor()

  // Cadrage : la scène tient dans le panneau, décalée vers le haut et la droite comme la maquette.
  let baseScale = 1
  const layout = () => {
    const w = W()
    const h = H()
    renderer.setSize(w, h, false)
    camera.aspect = w / h
    camera.updateProjectionMatrix()
    const visH = 2 * 10 * Math.tan(((38 / 2) * Math.PI) / 180)
    const visW = visH * camera.aspect
    baseScale = Math.min(1.05, (visH * 0.8) / 8.6, (visW * 0.95) / 8.6)
    root.position.set(visW * 0.06, visH * 0.1, 0)
  }
  layout()
  const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(layout)
  ro?.observe(el)

  // Parallaxe : le panneau entier suit le pointeur.
  let mx = 0
  let my = 0
  let tx = 0
  let ty = 0
  const host = el.parentElement ?? el
  const onMove = (e: PointerEvent) => {
    const r = host.getBoundingClientRect()
    if (!r.width || !r.height) return
    mx = ((e.clientX - r.left) / r.width - 0.5) * 2
    my = ((e.clientY - r.top) / r.height - 0.5) * 2
  }
  const onLeave = () => {
    mx = 0
    my = 0
  }
  host.addEventListener('pointermove', onMove)
  host.addEventListener('pointerleave', onLeave)

  const motion = deps.reducedMotion ? REDUCED_MOTION_FACTOR : 1
  const t0 = deps.now()
  let last = t0
  let raf = 0
  const tmp = new THREE.Vector3()
  const tmpB = new THREE.Vector3()
  const loop = (now: number) => {
    raf = deps.requestFrame(loop)
    const dt = Math.min(0.05, Math.max(0, now - last) / 1000)
    const elapsed = (now - t0) / 1000
    last = now
    const e = easeOutCubic(elapsed / HERO_INTRO_SECONDS)
    spin.rotation.y += dt * 0.12 * motion
    hub.rotation.y -= dt * 0.45 * motion
    hub.rotation.x += dt * 0.18 * motion
    hubCore.scale.setScalar(1 + Math.sin(elapsed * 2.4) * 0.07)
    rings[0].rotation.y += dt * 0.35 * motion
    rings[1].rotation.y -= dt * 0.22 * motion
    tx += (mx - tx) * 0.05
    ty += (my - ty) * 0.05
    root.rotation.y = tx * 0.35
    root.rotation.x = ty * 0.22
    root.scale.setScalar(baseScale * (0.72 + 0.28 * e))
    nodeMat.opacity = e
    lineMat.opacity = 0.17 * e
    ringMat.opacity = 0.2 * e
    satMat.opacity = e
    hubWireMat.opacity = 0.85 * e
    hubCoreMat.opacity = (0.28 + Math.sin(elapsed * 2.4) * 0.06) * e
    pMat.opacity = 0.95 * e
    particles.forEach((k, i) => {
      k.t += dt * k.sp * motion
      if (k.t >= 1) {
        k.t = 0
        k.n = pick(Math.random())
        k.up = Math.random() < 0.5
      }
      const node = nodes[k.n] as HeroNode
      const f = k.up ? k.t : 1 - k.t
      tmp.fromArray(node.n).lerp(tmpB.fromArray(node.p), f)
      pPos[i * 3] = tmp.x
      pPos[i * 3 + 1] = tmp.y
      pPos[i * 3 + 2] = tmp.z
    })
    pAttr.needsUpdate = true
    renderer.render(scene, camera)
  }
  raf = deps.requestFrame(loop)

  let disposed = false
  return {
    recolor,
    dispose: () => {
      if (disposed) return
      disposed = true
      deps.cancelFrame(raf)
      ro?.disconnect()
      host.removeEventListener('pointermove', onMove)
      host.removeEventListener('pointerleave', onLeave)
      geos.forEach((g) => g.dispose())
      mats.forEach((m) => m.dispose())
      tex.dispose()
      inst.dispose()
      renderer.dispose()
      renderer.domElement.remove()
    },
  }
}
