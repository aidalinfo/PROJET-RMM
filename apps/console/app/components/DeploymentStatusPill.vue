<script setup lang="ts">
// État d'un déploiement : programmé (attend sa date ou sa fenêtre), en cours, terminé, annulé.
import type { DeploymentStatus } from '~/utils/packages'

const props = defineProps<{ status: DeploymentStatus }>()

const tone = computed(() => {
  switch (props.status) {
    case 'scheduled':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'schedule' }
    case 'running':
      return { cls: 'bg-(--accent-soft) text-(--accent-strong)', icon: 'progress-activity' }
    case 'completed':
      return { cls: 'bg-(--ok-soft) text-(--ok)', icon: 'check-circle' }
    default:
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'block' }
  }
})
</script>

<template>
  <span class="rmm-pill" :class="tone.cls" :data-status="status">
    <RmmIcon :name="tone.icon" :size="14" :class="status === 'running' ? 'animate-spin' : ''" />{{ $t(`deployments.status.${status}`) }}
  </span>
</template>
