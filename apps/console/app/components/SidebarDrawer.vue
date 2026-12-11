<script setup lang="ts">
// Barre latérale de la coque. À partir de 960 px elle reste fixe à gauche (maquette §2) ; en dessous, elle
// devient un tiroir ouvert par le bouton « Menu » de l'en-tête (brandbook v0.3, décision du 8 décembre
// 2026, #125) : voile derrière, fermeture par Échap, par le voile ou par le bouton Fermer. Fermée, elle est
// `invisible` sous 960 px, donc hors de l'ordre de tabulation. La coque la ferme à chaque changement de page.
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'

const open = defineModel<boolean>('open', { default: false })

const { t } = useI18n()
const closeButton = ref<HTMLButtonElement | null>(null)

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && open.value) open.value = false
}

// Tiroir ouvert : le focus va au bouton Fermer et la page derrière ne défile plus.
watch(open, async (value) => {
  document.documentElement.style.overflow = value ? 'hidden' : ''
  if (value) {
    await nextTick()
    closeButton.value?.focus()
  }
})

onMounted(() => window.addEventListener('keydown', onKeydown))
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  document.documentElement.style.overflow = ''
})
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-40 bg-black/50 min-[960px]:hidden"
    aria-hidden="true"
    data-test="drawer-backdrop"
    @click="open = false"
  />
  <aside
    id="app-sidebar"
    class="rmm-side fixed inset-y-0 left-0 z-50 w-(--sidebar) max-w-[85vw] h-dvh flex flex-col gap-6 px-3.5 py-5 bg-(--side-bg) text-(--side-text) border-r border-(--side-border) overflow-y-auto transition-[transform,visibility] duration-200 min-[960px]:sticky min-[960px]:top-0 min-[960px]:z-auto min-[960px]:flex-none min-[960px]:h-screen min-[960px]:max-w-none min-[960px]:translate-x-0 min-[960px]:visible"
    :class="open ? 'translate-x-0' : '-translate-x-full invisible'"
    data-test="sidebar"
  >
    <button
      ref="closeButton"
      type="button"
      class="absolute top-3.5 right-2.5 rmm-icon-btn grid place-items-center rounded-(--radius-sm) bg-transparent text-(--side-text-2) cursor-pointer hover:bg-(--side-active) hover:text-(--side-text) min-[960px]:hidden"
      :title="t('nav.closeMenu')"
      :aria-label="t('nav.closeMenu')"
      data-test="drawer-close"
      @click="open = false"
    >
      <RmmIcon name="close" />
    </button>
    <slot />
  </aside>
</template>
