<script setup lang="ts">
// Pastille d'état d'une machine dans une exécution (pastilles de la maquette, boîte « Exécution en
// cours »). Une machine hors ligne est signalée en couleur d'avertissement, jamais en rouge (#125,
// arbitrage 2) : « En attente : hors ligne » quand l'ordre partira à son retour (passage planifié en
// file), « Non exécuté : hors ligne » quand il ne partira pas (hors ligne au lancement, rattrapage échu).
// L'orange est réservé à ces deux cas : un délai dépassé est un échec, en rouge (« Échec : délai
// dépassé ») ; une machine annulée est en gris. En attente, la pastille dit le motif réel rendu par le
// serveur (recette du 9/12) : hors ligne, fenêtre de maintenance fermée, machine désactivée, envoi imminent.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import { machineState, type ResultStatus, type WaitingReason } from '~/utils/execution-state'

const props = defineProps<{ status: ResultStatus; exitCode?: number | null; waitingReason?: WaitingReason | null }>()
const { t } = useI18n()

const tone = computed(() => {
  // Hors ligne (en attente de son retour ou non exécuté) : avertissement, par la règle commune.
  const state = machineState(props.status, props.exitCode)
  if (state === 'waiting_offline') return { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'event-repeat' }
  if (state === 'not_run_offline') return { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'cloud-off' }
  switch (props.status) {
    case 'completed':
      return props.exitCode === 0 ? { cls: 'bg-(--ok-soft) text-(--ok)', icon: 'check-circle' } : { cls: 'bg-(--err-soft) text-(--err)', icon: 'error' }
    case 'running':
      return { cls: 'bg-(--accent-soft) text-(--accent-strong)', icon: 'progress-activity' }
    case 'pending':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'schedule' }
    case 'timed_out':
      return { cls: 'bg-(--err-soft) text-(--err)', icon: 'timer-off' }
    case 'cancelled':
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'block' }
    default:
      return { cls: 'bg-(--err-soft) text-(--err)', icon: 'error' }
  }
})
const label = computed(() => (props.status === 'queued' && props.waitingReason ? t(`executions.waitingPill.${props.waitingReason}`) : t(`executions.status.${props.status}`)))
</script>

<template>
  <span class="rmm-pill" :class="tone.cls" :data-status="status" :data-state="machineState(status, exitCode)">
    <RmmIcon :name="tone.icon" :size="14" :class="status === 'running' ? 'animate-spin' : ''" />{{ label }}
  </span>
</template>
