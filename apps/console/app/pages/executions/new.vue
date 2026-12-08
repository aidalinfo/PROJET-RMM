<script setup lang="ts">
// Lancement d'un script. Sélection reçue par `?machines=<id>,<id>` (liste des appareils) et script de
// la bibliothèque par `?script=<id>` ; à l'envoi, le suivi en direct s'ouvre sur le détail.
// Largeur `max-w-read` (1 080 px) et non `max-w-form` : le formulaire contient le tableau des postes
// (MachinePicker), arbitrage du brandbook du 8 décembre 2026 (#122, #133).
import type { Schemas } from '@rmm/api-client'

import ExecutionLauncher from '~/components/ExecutionLauncher.vue'
import { parseIdList } from '~/utils/execution-route'

const { t } = useI18n()
const route = useRoute()
const toast = useToast()

useBreadcrumbs(['nav.executions', 'executions.new'])
useHead({ title: () => t('executions.new') })

const machineIds = computed(() => parseIdList(route.query.machines))
const scriptId = computed(() => parseIdList(route.query.script)[0] ?? null)

async function onStarted(created: Schemas['CreatedExecutionDto']) {
  if (created.offline.length) {
    toast.add({ title: t('executions.launch.sentWithOffline', { sent: created.dispatched.length, offline: created.offline.length }), icon: 'i-material-symbols-cloud-off-outline-rounded', color: 'warning' })
  } else {
    toast.add({ title: t('executions.launch.sent', { sent: created.dispatched.length }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  }
  await navigateTo(`/executions/${created.execution.id}`)
}
</script>

<template>
  <div class="flex flex-col gap-6 max-w-read">
    <BackButton to="/executions" />
    <div class="flex items-start gap-3.5">
      <span class="size-10 shrink-0 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="code" :size="22" /></span>
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('executions.launch.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('executions.launch.subtitle') }}</p>
      </div>
    </div>
    <div class="rmm-card p-6">
      <ExecutionLauncher :initial-machine-ids="machineIds" :initial-script-id="scriptId" @started="onStarted" />
    </div>
  </div>
</template>
