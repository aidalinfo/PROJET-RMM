<script setup lang="ts">
// Pastille d'état d'une machine dans une exécution (pastilles de la maquette, boîte « Exécution en
// cours »). « Hors ligne » est un état à part : jamais « en attente », jamais « en file ». Seul un
// passage de tâche planifiée attend le retour d'une machine (« En attente de rattrapage »).
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import type { ResultStatus } from '~/utils/execution-state'

const props = defineProps<{ status: ResultStatus; exitCode?: number | null }>()
const { t } = useI18n()

const tone = computed(() => {
  switch (props.status) {
    case 'completed':
      return props.exitCode === 0 ? { cls: 'bg-(--ok-soft) text-(--ok)', icon: 'check-circle' } : { cls: 'bg-(--err-soft) text-(--err)', icon: 'error' }
    case 'running':
      return { cls: 'bg-(--accent-soft) text-(--accent-strong)', icon: 'progress-activity' }
    case 'pending':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'schedule' }
    case 'queued':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'event-repeat' }
    case 'offline':
      return { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'cloud-off' }
    case 'timed_out':
      return { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'timer-off' }
    case 'cancelled':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'block' }
    default:
      return { cls: 'bg-(--err-soft) text-(--err)', icon: 'error' }
  }
})
</script>

<template>
  <span class="rmm-pill" :class="tone.cls" :data-status="status">
    <RmmIcon :name="tone.icon" :size="14" :class="status === 'running' ? 'animate-spin' : ''" />{{ t(`executions.status.${status}`) }}
  </span>
</template>
