<script setup lang="ts">
// Icône Material Symbols Rounded (maquette), servie localement par @nuxt/icon.
const props = defineProps<{ name: string; filled?: boolean; size?: number }>()
const icon = computed(() => `i-material-symbols-${props.name}${props.filled ? '-rounded' : '-outline-rounded'}`)
const style = computed(() => ({ width: `${props.size ?? 20}px`, height: `${props.size ?? 20}px` }))
</script>

<template>
  <UIcon :name="icon" :style="style" class="shrink-0" />
</template>
