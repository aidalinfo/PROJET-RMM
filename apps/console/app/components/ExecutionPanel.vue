<script setup lang="ts">
// Exécution de script sur UNE machine, à brancher dans un onglet du détail d'appareil :
// `<ExecutionPanel :machine-id="id" />`. Formulaire de lancement (machine imposée), puis suivi en
// direct de l'exécution lancée ; l'historique complet est sur /executions.
import type { Schemas } from '@rmm/api-client'
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'

import ExecutionLauncher from '~/components/ExecutionLauncher.vue'
import ExecutionLive from '~/components/ExecutionLive.vue'
import RmmIcon from '~/components/RmmIcon.vue'

defineProps<{ machineId: string }>()
const { t } = useI18n()
const current = ref<Schemas['CreatedExecutionDto'] | null>(null)
</script>

<template>
  <div class="flex flex-col gap-4">
    <template v-if="current">
      <div class="flex items-center gap-2 flex-wrap">
        <NuxtLink :to="`/executions/${current.execution.id}`" class="text-[13px]">{{ t('executions.panel.openDetail') }}</NuxtLink>
        <span class="flex-1" />
        <button type="button" class="rmm-btn" data-test="new-run" @click="current = null">
          <RmmIcon name="add" :size="18" />{{ t('executions.panel.newRun') }}
        </button>
      </div>
      <ExecutionLive :execution-id="current.execution.id" />
    </template>
    <div v-else class="rmm-card p-6">
      <ExecutionLauncher :fixed-machine-id="machineId" @started="current = $event" />
    </div>
  </div>
</template>
