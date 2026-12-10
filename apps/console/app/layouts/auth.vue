<script setup lang="ts">
// Gabarit des écrans de connexion (maquette « Connexion ») : formulaire à gauche, panneau sombre à droite
// avec la scène 3D animée (AuthHero, three.js empaqueté avec la console, chargé seulement ici). La pastille
// d'état ne donne aucun compte d'agents avant authentification (docs/console/maquette.md, E10 et E12).
// Sous 840 px (version téléphone, #125, #129) : une seule colonne, le logo au-dessus du formulaire, marges
// de 24 px ; le panneau sombre est masqué et la scène 3D n'est pas montée, donc three.js n'est pas chargé.
import { onBeforeUnmount, onMounted, ref } from 'vue'

const host = import.meta.client ? window.location.host : ''
const version = useRuntimeConfig().public.appVersion

/** Largeur à partir de laquelle le panneau sombre s'affiche (même seuil que les classes `min-[840px]:`). */
const WIDE_QUERY = '(min-width: 840px)'
const wide = ref(false)
let query: MediaQueryList | null = null
function onChange(event: MediaQueryListEvent) {
  wide.value = event.matches
}
onMounted(() => {
  query = window.matchMedia?.(WIDE_QUERY) ?? null
  wide.value = query?.matches ?? false
  query?.addEventListener('change', onChange)
})
onBeforeUnmount(() => query?.removeEventListener('change', onChange))
</script>

<template>
  <div class="min-h-screen grid grid-cols-1 min-[840px]:grid-cols-2 bg-(--bg) text-(--text)">
    <div class="min-w-0 min-h-svh flex flex-col justify-between gap-10 px-6 py-8 min-[840px]:gap-12 min-[840px]:px-14 min-[840px]:py-10">
      <AppLogo />
      <div class="w-full max-w-[380px] self-center flex flex-col gap-7">
        <slot />
      </div>
      <div class="flex flex-col gap-2" data-test="auth-footer">
        <LegalLinks />
        <div class="flex justify-between gap-4 text-small text-(--text-3)">
          <span class="min-w-0 truncate">{{ host }}</span>
          <span class="flex-none">{{ $t('app.version', { version }) }}</span>
        </div>
      </div>
    </div>
    <div class="hidden min-[840px]:flex relative overflow-hidden min-h-[460px] flex-col justify-between gap-4 px-14 pt-11 pb-14 bg-(--side-bg) text-(--side-text) border-l border-(--side-border)" data-test="auth-panel">
      <AuthHero v-if="wide" />
      <div class="absolute inset-x-0 bottom-0 h-[52%] bg-linear-to-t from-(--side-bg) from-[38%] to-transparent pointer-events-none" />
      <div class="relative self-start flex items-center gap-2 h-[30px] px-3 rounded-full border border-(--side-text)/16 bg-(--side-bg)/75 text-small text-(--side-text-2) pointer-events-none" data-test="auth-hero-status">
        <span class="size-[7px] rounded-full bg-(--ok)" />{{ $t('auth.hero.status', { host }) }}
      </div>
      <div class="relative flex flex-col gap-4 pointer-events-none">
        <p class="m-0 font-semibold tracking-[-0.025em] text-display max-w-[520px] text-balance">{{ $t('auth.hero.title') }}</p>
        <p class="m-0 text-(--side-text-2) max-w-[440px] text-lead">{{ $t('auth.hero.subtitle') }}</p>
        <div class="flex gap-[18px] flex-wrap mt-1 text-small text-(--side-text-2)">
          <span class="flex items-center gap-1.5"><span class="size-2 rounded-full bg-(--accent)" />{{ $t('auth.hero.online') }}</span>
          <span class="flex items-center gap-1.5"><span class="size-2 rounded-full bg-(--warn)" />{{ $t('auth.hero.alert') }}</span>
          <span class="flex items-center gap-1.5"><span class="size-2 rounded-full bg-(--side-text-2) opacity-60" />{{ $t('auth.hero.offline') }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
