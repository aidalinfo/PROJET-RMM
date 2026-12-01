<script setup lang="ts">
// Icône d'appareil de la maquette (pastille --surface-2) avec le point d'état en bas à droite.
const props = withDefaults(defineProps<{ os?: string | null; online?: boolean; disabled?: boolean; size?: 'sm' | 'md' | 'lg' }>(), { size: 'sm' })
const ICONS: Record<string, string> = { macos: 'laptop-mac', linux: 'dns', android: 'mobile-2' }
const icon = computed(() => (props.os && ICONS[props.os]) || 'computer')
const dot = computed(() => (props.disabled ? 'bg-(--text-3)' : props.online ? 'bg-(--ok)' : 'bg-(--text-3)'))
const box = computed(() => ({ sm: 'size-[38px] rounded-(--radius-sm)', md: 'size-11 rounded-(--radius-sm)', lg: 'size-16 rounded-(--radius) border border-(--border) bg-(--surface)!' })[props.size])
const iconSize = computed(() => ({ sm: 20, md: 24, lg: 32 })[props.size])
</script>

<template>
  <div class="relative flex-none grid place-items-center bg-(--surface-2) text-(--text-2)" :class="box">
    <RmmIcon :name="icon" :size="iconSize" />
    <span class="absolute -right-[3px] -bottom-[3px] size-[11px] rounded-full border-2 border-(--surface)" :class="dot" />
  </div>
</template>
