<script setup lang="ts">
// Pastille « supprimé » d'une ligne d'historique (exécution, déploiement, campagne) : la machine a été
// retirée du parc, son nom d'hôte et son historique sont conservés (ADR 0012).
</script>

<template>
  <span class="rmm-pill bg-(--surface-2) text-(--text-2) shrink-0" :title="$t('devices.deletedHint')" data-test="machine-deleted"><span class="size-1.5 rounded-full bg-current" />{{ $t('devices.status.deleted') }}</span>
</template>
