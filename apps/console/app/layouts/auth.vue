<script setup lang="ts">
// Gabarit des écrans de connexion (maquette « Connexion ») : formulaire à gauche, panneau sombre à droite.
// Le panneau est statique (pas d'animation three.js chargée d'un CDN, ni de compteur d'agents avant
// authentification : docs/console/maquette.md, écarts E10 et E12).
const host = import.meta.client ? window.location.host : ''
const version = useRuntimeConfig().public.appVersion

const nodes = Array.from({ length: 42 }, (_, i) => {
  const a = i * 2.399963
  const r = 38 + ((i * 37) % 23)
  const state = i % 11 === 3 ? 'warn' : i % 4 === 1 ? 'off' : 'on'
  return { x: 50 + Math.cos(a) * r * 0.9, y: 46 + Math.sin(a) * r * 0.62, state }
})
</script>

<template>
  <div class="min-h-screen grid grid-cols-[repeat(auto-fit,minmax(420px,1fr))] bg-(--bg) text-(--text)">
    <div class="flex flex-col justify-between gap-12 px-14 py-10">
      <AppLogo />
      <div class="w-full max-w-[380px] self-center flex flex-col gap-7">
        <slot />
      </div>
      <div class="flex justify-between text-xs text-(--text-3)">
        <span>{{ host }}</span>
        <span>{{ $t('auth.version', { version }) }}</span>
      </div>
    </div>
    <div class="relative overflow-hidden min-h-[460px] flex flex-col justify-end gap-4 px-14 pt-11 pb-14 bg-(--side-bg) text-(--side-text) border-l border-(--side-border)">
      <svg class="absolute inset-0 w-full h-full opacity-90" viewBox="0 0 100 100" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
        <g v-for="(n, i) in nodes" :key="i">
          <line v-if="n.state !== 'off'" x1="50" y1="46" :x2="n.x" :y2="n.y" stroke="var(--accent)" stroke-width="0.12" opacity="0.35" />
          <circle :cx="n.x" :cy="n.y" r="0.9" :fill="n.state === 'on' ? 'var(--accent)' : n.state === 'warn' ? 'var(--warn)' : 'var(--side-text-2)'" :opacity="n.state === 'off' ? 0.45 : 1" />
        </g>
        <circle cx="50" cy="46" r="3.2" fill="none" stroke="var(--accent)" stroke-width="0.3" />
        <circle cx="50" cy="46" r="1.8" fill="var(--accent)" opacity="0.5" />
      </svg>
      <div class="absolute inset-x-0 bottom-0 h-[52%] bg-linear-to-t from-(--side-bg) from-40% to-transparent pointer-events-none" />
      <div class="relative flex flex-col gap-4">
        <p class="m-0 font-semibold tracking-[-0.025em] text-[46px] leading-[1.05] max-w-[520px] text-balance">{{ $t('auth.hero.title') }}</p>
        <p class="m-0 text-(--side-text-2) max-w-[440px] text-[15px]">{{ $t('auth.hero.subtitle') }}</p>
        <div class="flex gap-[18px] flex-wrap mt-1 text-xs text-(--side-text-2)">
          <span class="flex items-center gap-1.5"><span class="size-2 rounded-full bg-(--accent)" />{{ $t('auth.hero.online') }}</span>
          <span class="flex items-center gap-1.5"><span class="size-2 rounded-full bg-(--warn)" />{{ $t('auth.hero.alert') }}</span>
          <span class="flex items-center gap-1.5"><span class="size-2 rounded-full bg-(--side-text-2) opacity-60" />{{ $t('auth.hero.offline') }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
