<script setup lang="ts">
// « Filtres » commun à toutes les listes (#125, arbitrages de la designeuse) : un seul modèle à toutes les
// largeurs. À côté du filtre principal, un bouton « Filtres » qui porte le nombre de filtres posés ouvre
// les autres filtres : un panneau ancré sous le bouton au bureau, une feuille qui monte du bas au téléphone.
// Les filtres posés s'affichent en étiquettes retirables sous la barre (FilterChips), hors de ce composant.
//
// Le contenu reste dans le DOM, fermé (`hidden`) : les champs gardent leur saisie et la page garde la main
// sur leur état. Échap, la croix du téléphone, le fond de la feuille ou un clic hors du panneau le ferment.
import { computed, onBeforeUnmount, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'

const props = withDefaults(defineProps<{ count?: number; buttonClass?: string }>(), { count: 0, buttonClass: '' })
const open = defineModel<boolean>('open', { default: false })
const { t } = useI18n()

const id = `filters-${useId()}`
const root = ref<HTMLElement | null>(null)
const label = computed(() => (props.count ? t('common.filtersCount', { n: props.count }) : t('common.filters')))

function close() {
  open.value = false
}
function onKey(event: KeyboardEvent) {
  if (event.key === 'Escape') close()
}
function onPointer(event: PointerEvent) {
  if (root.value && event.target instanceof Node && !root.value.contains(event.target)) close()
}
watch(open, (value) => {
  if (typeof document === 'undefined') return
  if (value) {
    document.addEventListener('keydown', onKey)
    document.addEventListener('pointerdown', onPointer)
  } else {
    document.removeEventListener('keydown', onKey)
    document.removeEventListener('pointerdown', onPointer)
  }
})
onBeforeUnmount(() => {
  if (typeof document === 'undefined') return
  document.removeEventListener('keydown', onKey)
  document.removeEventListener('pointerdown', onPointer)
})
</script>

<template>
  <div ref="root" class="relative" data-test="filters">
    <button type="button" class="rmm-btn h-[38px]! shrink-0" :class="buttonClass" :aria-expanded="open" :aria-controls="id" data-test="filters-toggle" @click="open = !open">
      <RmmIcon name="tune" :size="18" />{{ label }}
    </button>
    <!-- Fond de la feuille du bas, au téléphone seulement. -->
    <div :class="open ? '' : 'hidden'" class="sm:hidden fixed inset-0 z-40 bg-black/40" aria-hidden="true" data-test="filters-backdrop" @click="close" />
    <div
      :id="id"
      role="dialog"
      :aria-label="t('common.filters')"
      :class="open ? '' : 'hidden'"
      class="z-50 flex flex-col gap-3 p-4 bg-(--surface) border border-(--border) shadow-[0_8px_24px_oklch(0_0_0/.14)] overflow-y-auto sm:absolute sm:top-full sm:left-0 sm:mt-2 sm:w-[min(560px,calc(100vw-48px))] sm:max-h-[70vh] sm:rounded-(--radius) max-sm:fixed max-sm:inset-x-0 max-sm:bottom-0 max-sm:max-h-[85vh] max-sm:rounded-t-(--radius) max-sm:pb-6"
      data-test="filters-panel"
    >
      <div class="sm:hidden flex items-center justify-between">
        <span class="rmm-h2">{{ t('common.filters') }}</span>
        <button type="button" class="size-11 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" :aria-label="t('common.close')" data-test="filters-close" @click="close">
          <RmmIcon name="close" :size="20" />
        </button>
      </div>
      <slot />
    </div>
  </div>
</template>
