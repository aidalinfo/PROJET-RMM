<script setup lang="ts">
// Détail d'une tâche planifiée (issue #98) : prochain et dernier passage, modification (droit de lancer
// des scripts), et historique de ses passages, chacun une exécution ordinaire. Toute la page, réglages
// compris, en `max-w-read` : le formulaire contient le tableau des postes (#122, #133).
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { formatInZone } from '~/utils/packages'

type Task = Schemas['ScheduledTaskDto']

const { t, locale } = useI18n()
const api = useRmmClient()
const route = useRoute()
const toast = useToast()
const { can } = useRmmMe()

const id = computed(() => String(route.params.id))
const task = ref<Task | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)
// Le formulaire repart de la tâche enregistrée après chaque modification.
const formKey = ref(0)

useBreadcrumbs(['nav.executions', 'scheduledTasks.title'])
useHead({ title: () => task.value?.name ?? t('scheduledTasks.title') })

async function load() {
  try {
    const { data, error } = await api.GET('/scheduled-tasks/{id}', { params: { path: { id: id.value } } })
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    task.value = data
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
onMounted(load)

function onSaved(saved: Task) {
  task.value = saved
  formKey.value += 1
  toast.add({ title: t('scheduledTasks.updated', { name: saved.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
}
</script>

<template>
  <div class="flex flex-col gap-6 max-w-read">
    <BackButton to="/scheduled-tasks" />
    <div v-if="state === 'error'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="load-error">
      {{ $t('scheduledTasks.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
    </div>
    <div v-else-if="state === 'pending' || !task" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <div class="flex items-start gap-3.5">
        <span class="size-10 shrink-0 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="event-repeat" :size="22" /></span>
        <div class="flex flex-col gap-1.5">
          <h1 class="rmm-h1">{{ task.name }}</h1>
          <p class="m-0 text-(--text-2) text-ui flex flex-wrap gap-x-4 gap-y-1">
            <span data-test="next-run">{{ $t('scheduledTasks.next') }} : {{ task.next_run_at ? formatInZone(task.next_run_at, task.timezone, locale) : $t('scheduledTasks.paused') }}</span>
            <span v-if="task.last_run_at">{{ $t('scheduledTasks.last') }} : {{ formatInZone(task.last_run_at, task.timezone, locale) }}</span>
          </p>
        </div>
      </div>

      <section v-if="can('run_commands')" class="flex flex-col gap-3">
        <h2 class="rmm-h2">{{ $t('scheduledTasks.settings') }}</h2>
        <ScheduledTaskForm :key="formKey" :task="task" @saved="onSaved" />
      </section>

      <section class="flex flex-col gap-3">
        <h2 class="rmm-h2">{{ $t('scheduledTasks.runs') }}</h2>
        <ExecutionHistory :scheduled-task-id="task.id" :author-name="() => $t('scheduledTasks.author')" />
      </section>
    </template>
  </div>
</template>
