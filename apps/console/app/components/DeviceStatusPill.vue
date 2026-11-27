<script setup lang="ts">
// Pastille d'état d'un appareil : en ligne, hors ligne, ou désactivé (l'agent est refusé à sa connexion).
const props = defineProps<{ status: 'online' | 'offline'; disabled?: boolean }>()
const tone = computed(() => (props.disabled ? 'bg-(--warn-soft) text-(--warn)' : props.status === 'online' ? 'bg-(--ok-soft) text-(--ok)' : 'bg-(--surface-2) text-(--text-2)'))
const key = computed(() => (props.disabled ? 'devices.status.disabled' : `devices.status.${props.status}`))
</script>

<template>
  <span class="rmm-pill" :class="tone"><span class="size-1.5 rounded-full bg-current" />{{ $t(key) }}</span>
</template>
