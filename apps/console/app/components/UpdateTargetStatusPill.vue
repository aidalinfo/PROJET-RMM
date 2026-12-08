<script setup lang="ts">
// État d'une machine dans une campagne de mise à jour de l'agent (mécanisme 7) : en attente, ordre
// envoyé, téléchargement, période d'essai, installation à confirmer sur le téléphone (Android), réussie ; refusée (binaire non conforme), retour arrière,
// échec ; hors champ (pas de binaire pour ce système, déjà à jour, annulée).
import { type UpdateTargetStatus, targetTone } from '~/utils/agent-updates'

const props = defineProps<{ status: UpdateTargetStatus }>()

const ICONS: Record<UpdateTargetStatus, string> = {
  pending: 'schedule',
  sent: 'upload',
  downloading: 'download',
  verified: 'progress-activity',
  awaiting_user: 'pending-actions',
  succeeded: 'check-circle',
  rejected: 'shield-lock',
  rolled_back: 'restart-alt',
  unsupported: 'info',
  failed: 'error',
  skipped: 'check-circle',
  cancelled: 'block',
}

const tone = computed(() => {
  const cls = {
    ok: 'bg-(--ok-soft) text-(--ok)',
    err: 'bg-(--err-soft) text-(--err)',
    active: 'bg-(--accent-soft) text-(--accent-strong)',
    neutral: 'bg-(--surface-2) text-(--text-2)',
  }[targetTone(props.status)]
  return { cls, icon: ICONS[props.status] }
})
</script>

<template>
  <span class="rmm-pill" :class="tone.cls" :data-status="status" :title="status === 'awaiting_user' ? $t('agentUpdates.targetHelp.awaiting_user') : undefined">
    <RmmIcon :name="tone.icon" :size="14" :class="status === 'verified' ? 'animate-spin' : ''" />{{ $t(`agentUpdates.targetStatus.${status}`) }}
  </span>
</template>
