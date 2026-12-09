<script setup lang="ts">
// Nouvelle tâche planifiée (issue #98) ; à l'enregistrement, le détail s'ouvre avec le prochain passage.
// Largeur `max-w-read` (1 080 px) et non `max-w-form` : le formulaire contient le tableau des postes
// (MachinePicker), arbitrage du brandbook (#122, #133).
import type { Schemas } from '@rmm/api-client'

const { t } = useI18n()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.executions', 'scheduledTasks.title', 'scheduledTasks.new'])
useHead({ title: () => t('scheduledTasks.new') })

async function onSaved(task: Schemas['ScheduledTaskDto']) {
  toast.add({ title: t('scheduledTasks.created', { name: task.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  await navigateTo(`/scheduled-tasks/${task.id}`)
}
</script>

<template>
  <div class="flex flex-col gap-6 max-w-read">
    <BackButton to="/scheduled-tasks" />
    <div class="flex items-start gap-3.5">
      <span class="size-10 shrink-0 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="event-repeat" :size="22" /></span>
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('scheduledTasks.new') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('scheduledTasks.form.subtitle') }}</p>
      </div>
    </div>
    <div v-if="meStatus === 'success' && !can('run_commands')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('executions.launch.notAllowed') }}</div>
    <ScheduledTaskForm v-else @saved="onSaved" />
  </div>
</template>
