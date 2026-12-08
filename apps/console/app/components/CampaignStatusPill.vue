<script setup lang="ts">
// État d'une campagne de mise à jour de l'agent : en cours, arrêtée (seuil d'échecs dépassé), terminée,
// annulée, expirée (échéance atteinte : machines non terminées closes).
import type { CampaignStatus } from '~/utils/agent-updates'

const props = defineProps<{ status: CampaignStatus }>()

const tone = computed(() => {
  switch (props.status) {
    case 'running':
      return { cls: 'bg-(--accent-soft) text-(--accent-strong)', icon: 'progress-activity' }
    case 'stopped':
      return { cls: 'bg-(--err-soft) text-(--err)', icon: 'pan-tool' }
    case 'completed':
      return { cls: 'bg-(--ok-soft) text-(--ok)', icon: 'check-circle' }
    case 'expired':
      return { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'timer-off' }
    default:
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'block' }
  }
})
</script>

<template>
  <span class="rmm-pill" :class="tone.cls" :data-status="status">
    <RmmIcon :name="tone.icon" :size="14" :class="status === 'running' ? 'animate-spin' : ''" />{{ $t(`agentUpdates.status.${status}`) }}
  </span>
</template>
