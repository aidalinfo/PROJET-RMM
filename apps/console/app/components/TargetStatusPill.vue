<script setup lang="ts">
// État d'une machine dans un déploiement (lot 5 critère 1). « Hors ligne » est un état à part : la
// relance le reprend, comme « Échec » ; « Réussi, redémarrage requis » compte comme traité ; « Non
// applicable » (système qui ne convient pas, machine d'un groupe) n'est ni un échec ni relancé.
import type { TargetStatus } from '~/utils/packages'

const props = defineProps<{ status: TargetStatus }>()

const tone = computed(() => {
  switch (props.status) {
    case 'succeeded':
      return { cls: 'bg-(--ok-soft) text-(--ok)', icon: 'check-circle' }
    case 'succeeded_reboot_required':
      return { cls: 'bg-(--ok-soft) text-(--ok)', icon: 'restart-alt' }
    case 'running':
      return { cls: 'bg-(--accent-soft) text-(--accent-strong)', icon: 'progress-activity' }
    case 'pending':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'schedule' }
    case 'offline':
      return { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'cloud-off' }
    case 'cancelled':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'block' }
    case 'not_applicable':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'info' }
    default:
      return { cls: 'bg-(--err-soft) text-(--err)', icon: 'error' }
  }
})
</script>

<template>
  <span class="rmm-pill" :class="tone.cls" :data-status="status">
    <RmmIcon :name="tone.icon" :size="14" :class="status === 'running' ? 'animate-spin' : ''" />{{ $t(`deployments.targetStatus.${status}`) }}
  </span>
</template>
