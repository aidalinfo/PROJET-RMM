<script setup lang="ts">
import { computed } from 'vue'
// Pastille d'état d'un appareil : en ligne, hors ligne, ou désactivé (l'agent est refusé à sa connexion).
const props = defineProps<{ status: 'online' | 'offline'; disabled?: boolean }>()
const tone = computed(() => (props.disabled ? 'bg-(--warn-soft) text-(--warn)' : props.status === 'online' ? 'bg-(--ok-soft) text-(--ok)' : 'bg-(--neutral-soft) text-(--neutral)'))
const key = computed(() => (props.disabled ? 'devices.status.disabled' : `devices.status.${props.status}`))
const icon = computed(() => props.disabled ? 'block' : props.status === 'online' ? 'check-circle' : 'cloud-off')
</script>

<template>
  <span class="rmm-pill" :class="tone"><RmmIcon :name="icon" :size="14" />{{ $t(key) }}</span>
</template>
