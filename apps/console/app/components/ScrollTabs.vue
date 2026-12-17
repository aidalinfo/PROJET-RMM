<script setup lang="ts">
// Barre d'onglets qui défile (#202) : quand les onglets ne tiennent pas (fiche appareil à 1 280 px, téléphone),
// un fondu et un chevron apparaissent du côté où il reste des onglets cachés ; le chevron fait défiler. À
// l'arrivée, l'onglet actif (`aria-current="page"`) est amené dans la vue, et y est ramené tant que les onglets
// changent de taille (icônes et polices chargées après coup) jusqu'à ce que la personne fasse défiler elle-même.
// Les bords sont remesurés au défilement, au redimensionnement de la barre ET de ses onglets, et une fois les
// polices prêtes : la directive `v-scroll-fade` ne voyait pas un contenu qui s'élargit seul.
import { onBeforeUnmount, onMounted, onUpdated, ref } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import { fadeEdges } from '~/utils/scroll-fade'

defineProps<{ label: string }>()

const { t } = useI18n()
const nav = ref<HTMLElement | null>(null)
const edges = ref({ start: false, end: false })

function update() {
  const el = nav.value
  if (!el) return
  const next = fadeEdges(el.scrollLeft, el.clientWidth, el.scrollWidth)
  if (next.start !== edges.value.start || next.end !== edges.value.end) edges.value = next
}

/** Marge laissée à côté d'un onglet amené dans la vue, pour qu'il ne soit pas sous un chevron. */
const EDGE = 48

function revealActive() {
  const el = nav.value
  const active = el?.querySelector<HTMLElement>('[aria-current="page"]')
  if (!el || !active) return
  const left = active.offsetLeft
  const right = left + active.offsetWidth
  if (left < el.scrollLeft + EDGE) el.scrollLeft = Math.max(0, left - EDGE)
  else if (right > el.scrollLeft + el.clientWidth - EDGE) el.scrollLeft = right - el.clientWidth + EDGE
  update()
}

// Vrai jusqu'au premier geste de la personne sur la barre : les remesures ramènent l'onglet actif.
let follow = true
function stopFollowing() {
  follow = false
}
function settle() {
  if (follow) revealActive()
  else update()
}

function scrollStep(direction: -1 | 1) {
  const el = nav.value
  if (!el) return
  stopFollowing()
  const left = direction * Math.max(120, Math.round(el.clientWidth * 0.6))
  if (typeof el.scrollBy === 'function') el.scrollBy({ left, behavior: 'smooth' })
  else el.scrollLeft += left
}

let observer: ResizeObserver | null = null
// Onglet actif au dernier rendu : quand il change (navigation), il redevient celui qu'on suit.
let lastActive: Element | null = null
function observe() {
  const el = nav.value
  if (!observer || !el) return
  observer.disconnect()
  observer.observe(el)
  for (const child of Array.from(el.children)) observer.observe(child)
}

onMounted(() => {
  observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(settle)
  observe()
  revealActive()
  requestAnimationFrame(settle)
  void document.fonts?.ready.then(settle)
  lastActive = nav.value?.querySelector('[aria-current="page"]') ?? null
})
onUpdated(() => {
  observe()
  const active = nav.value?.querySelector('[aria-current="page"]') ?? null
  if (active !== lastActive) {
    lastActive = active
    follow = true
  }
  settle()
})
onBeforeUnmount(() => observer?.disconnect())

defineExpose({ update, revealActive })
</script>

<template>
  <div class="relative" data-test="scroll-tabs">
    <nav
      ref="nav"
      class="rmm-scroll-fade relative flex gap-1 border-b border-(--border) overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
      :data-fade-start="edges.start ? '' : undefined"
      :data-fade-end="edges.end ? '' : undefined"
      :aria-label="label"
      @scroll.passive="update"
      @wheel.passive="stopFollowing"
      @pointerdown="stopFollowing"
      @keydown="stopFollowing"
    >
      <slot />
    </nav>
    <!-- Chevrons hors de la barre (le fondu ne les atteint pas), 44 px de haut, bordure basse prolongée. -->
    <button
      v-if="edges.start"
      type="button"
      class="absolute left-0 inset-y-0 border-b border-(--border) w-11 min-[960px]:w-9 grid place-items-center bg-(--bg) text-(--text-2) cursor-pointer hover:text-(--text) shadow-[8px_0_8px_-4px_var(--bg)]"
      :aria-label="t('common.scrollPrev')"
      :title="t('common.scrollPrev')"
      data-test="tabs-prev"
      @click="scrollStep(-1)"
    >
      <RmmIcon name="chevron-left" :size="20" />
    </button>
    <button
      v-if="edges.end"
      type="button"
      class="absolute right-0 inset-y-0 border-b border-(--border) w-11 min-[960px]:w-9 grid place-items-center bg-(--bg) text-(--text-2) cursor-pointer hover:text-(--text) shadow-[-8px_0_8px_-4px_var(--bg)]"
      :aria-label="t('common.scrollNext')"
      :title="t('common.scrollNext')"
      data-test="tabs-next"
      @click="scrollStep(1)"
    >
      <RmmIcon name="chevron-right" :size="20" />
    </button>
  </div>
</template>
