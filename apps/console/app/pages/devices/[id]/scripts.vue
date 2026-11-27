<script setup lang="ts">
// Onglet « Scripts » du détail d'un appareil : exécution d'un script sur cette machine, suivie en direct
// (`ExecutionPanel`, lot 3). L'historique complet reste sur /executions.
import { useDeviceContext } from '~/composables/useDeviceContext'

const { machine } = useDeviceContext()
const { can, status } = useRmmMe()
</script>

<template>
  <div v-if="status === 'pending' || status === 'idle'" class="rmm-card px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
  <div v-else-if="!can('run_commands')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="scripts-forbidden">{{ $t('devices.scripts.forbidden') }}</div>
  <ExecutionPanel v-else-if="machine" :key="machine.id" :machine-id="machine.id" />
</template>
