<script setup lang="ts">
// Logo de la maquette : carré accent avec l'icône « hub », nom du produit et sous-titre.
defineProps<{ size?: 'sm' | 'md'; inverted?: boolean }>()
</script>

<template>
  <div class="flex items-center gap-[10px]">
    <div
      class="grid place-items-center bg-(--accent) text-(--accent-ink) rounded-(--radius-sm)"
      :class="size === 'sm' ? 'size-8' : 'size-[34px]'"
    >
      <RmmIcon name="hub" :size="size === 'sm' ? 19 : 20" />
    </div>
    <div class="flex flex-col leading-[1.15]">
      <span class="font-semibold tracking-[-0.01em]" :class="size === 'sm' ? 'text-lead' : 'text-read'">{{ $t('app.name') }}</span>
      <span :class="[size === 'sm' ? 'text-caption' : 'text-small', inverted ? 'text-(--side-text-2)' : 'text-(--text-2)']">{{ $t('app.tagline') }}</span>
    </div>
  </div>
</template>
