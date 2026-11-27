<script setup lang="ts">
// Fond animé du panneau droit des écrans de connexion (maquette « Connexion ») : scène three.js
// (app/utils/auth-hero.ts) chargée à la demande, donc seulement sur ces écrans. Sans WebGL, ou si la
// scène ne peut pas démarrer, le dessin statique ci-dessous la remplace.
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'

import type { HeroHandle } from '~/utils/auth-hero'

const host = ref<HTMLElement | null>(null)
const fallback = ref(false)
let hero: HeroHandle | null = null
let themeObserver: MutationObserver | null = null
let unmounted = false

// Dessin de repli : mêmes états, même spirale, sans mouvement.
const nodes = Array.from({ length: 42 }, (_, i) => {
  const a = i * 2.399963
  const r = 38 + ((i * 37) % 23)
  const state = i % 11 === 3 ? 'warn' : i % 4 === 1 ? 'off' : 'on'
  return { x: 50 + Math.cos(a) * r * 0.9, y: 46 + Math.sin(a) * r * 0.62, state }
})

function webglAvailable(): boolean {
  try {
    const canvas = document.createElement('canvas')
    return Boolean(canvas.getContext('webgl2') ?? canvas.getContext('webgl'))
  } catch {
    return false
  }
}

onMounted(async () => {
  // Nuxt rend le gabarit d'un composant `.client` un tour après son montage (`mounted$`) : la
  // référence n'existe qu'après ce tour. Démonté avant : l'observateur est arrêté, rien ne démarre.
  const el = host.value ?? (await new Promise<HTMLElement>((resolve) => {
    const stop = watch(host, (value) => {
      if (value) {
        stop()
        resolve(value)
      }
    }, { flush: 'post' })
  }))
  if (unmounted) return
  if (!webglAvailable()) {
    fallback.value = true
    return
  }
  try {
    const [THREE, { createHeroScene, canvasColorReader }] = await Promise.all([import('three'), import('~/utils/auth-hero')])
    if (unmounted) return
    hero = createHeroScene(THREE, el, {
      createRenderer: () => new THREE.WebGLRenderer({ antialias: true, alpha: true }),
      requestFrame: (cb) => window.requestAnimationFrame(cb),
      cancelFrame: (id) => window.cancelAnimationFrame(id),
      now: () => performance.now(),
      reducedMotion: window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false,
      devicePixelRatio: window.devicePixelRatio || 1,
      readColor: canvasColorReader(el),
    })
    // Thème clair/sombre : @nuxtjs/color-mode change la classe de <html>, les jetons suivent.
    themeObserver = new MutationObserver(() => hero?.recolor())
    themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'data-theme'] })
  } catch (error) {
    console.warn('[auth-hero] scène 3D indisponible, dessin statique affiché', error)
    hero?.dispose()
    hero = null
    fallback.value = true
  }
})

onBeforeUnmount(() => {
  unmounted = true
  themeObserver?.disconnect()
  themeObserver = null
  hero?.dispose()
  hero = null
})
</script>

<template>
  <div ref="host" class="absolute inset-0" data-test="auth-hero">
    <svg v-if="fallback" class="absolute inset-0 w-full h-full opacity-90" viewBox="0 0 100 100" preserveAspectRatio="xMidYMid slice" aria-hidden="true" data-test="auth-hero-fallback">
      <g v-for="(n, i) in nodes" :key="i">
        <line v-if="n.state !== 'off'" x1="50" y1="46" :x2="n.x" :y2="n.y" stroke="var(--accent)" stroke-width="0.12" opacity="0.35" />
        <circle :cx="n.x" :cy="n.y" r="0.9" :fill="n.state === 'on' ? 'var(--accent)' : n.state === 'warn' ? 'var(--warn)' : 'var(--side-text-2)'" :opacity="n.state === 'off' ? 0.45 : 1" />
      </g>
      <circle cx="50" cy="46" r="3.2" fill="none" stroke="var(--accent)" stroke-width="0.3" />
      <circle cx="50" cy="46" r="1.8" fill="var(--accent)" opacity="0.5" />
    </svg>
  </div>
</template>
