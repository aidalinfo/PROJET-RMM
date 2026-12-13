<script setup lang="ts">
// Tâches planifiées (issue #98) : scripts de la bibliothèque lancés à intervalle régulier. Chaque
// ligne montre la récurrence dans son fuseau et le prochain passage ; le détail donne l'historique.
import type { Schemas } from '@rmm/api-client'

import RmmMoreMenu from '~/components/RmmMoreMenu.vue'
import { apiErrorKey } from '~/utils/api-errors'
import type { MoreMenuItem } from '~/utils/more-menu'
import { formatInZone, inUseErrorKey } from '~/utils/packages'

type Task = Schemas['ScheduledTaskDto']

const { t, locale } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.executions', 'scheduledTasks.title'])
useHead({ title: () => t('scheduledTasks.title') })

const items = ref<Task[]>([])
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load() {
  try {
    const { data, error } = await api.GET('/scheduled-tasks', { params: { query: { limit: 200 } } })
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    items.value = data.items
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
onMounted(load)

const deleting = ref<Task | null>(null)
const deleteOpen = computed({ get: () => deleting.value !== null, set: (v) => { if (!v) deleting.value = null } })
const deletePending = ref(false)
const deleteError = ref<string | null>(null)
// Modifier et Supprimer dans le « ⋯ » de la ligne (#125) : Supprimer jamais en icône seule, en dernier,
// en rouge, confirmé par une fenêtre qui nomme la tâche.
function rowMenu(task: Task): MoreMenuItem[] {
  return [
    { label: t('scheduledTasks.edit'), icon: 'i-material-symbols-edit-outline-rounded', to: `/scheduled-tasks/${task.id}`, test: 'edit-task' },
    { label: t('scheduledTasks.deleteAction'), icon: 'i-material-symbols-delete-outline-rounded', danger: true, test: 'delete-task', onSelect: () => askDelete(task) },
  ]
}

function askDelete(task: Task) {
  deleteError.value = null
  deleting.value = task
}
async function remove() {
  const task = deleting.value
  if (!task || deletePending.value) return
  deletePending.value = true
  deleteError.value = null
  try {
    const { error } = await api.DELETE('/scheduled-tasks/{id}', { params: { path: { id: task.id } } })
    if (error) {
      deleteError.value = t(inUseErrorKey(error, 'parc.errors.conflict'))
      return
    }
    toast.add({ title: t('scheduledTasks.deleted', { name: task.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    deleting.value = null
    await load()
  } catch (e) {
    deleteError.value = t(apiErrorKey(e))
  } finally {
    deletePending.value = false
  }
}

const cols = 'grid-cols-[minmax(180px,1.3fr)_minmax(160px,1fr)_minmax(150px,1fr)_minmax(200px,1.2fr)_120px_80px]'
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="rmm-page-head" data-test="page-head">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('scheduledTasks.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('scheduledTasks.subtitle') }}</p>
      </div>
      <NuxtLink v-if="can('run_commands')" to="/scheduled-tasks/new" class="rmm-btn rmm-btn--primary no-underline hover:no-underline" data-test="new-task">
        <RmmIcon name="add" :size="18" />{{ $t('scheduledTasks.new') }}
      </NuxtLink>
    </div>
    <ExecutionsTabs active="scheduled" />

    <div v-if="meStatus === 'success' && !can('view_machines')" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('parc.forbidden') }}</div>
    <div v-else class="rmm-card overflow-x-auto">
      <div class="min-w-[960px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
          <span>{{ $t('scheduledTasks.columns.name') }}</span><span>{{ $t('scheduledTasks.columns.script') }}</span><span>{{ $t('scheduledTasks.columns.recurrence') }}</span><span>{{ $t('scheduledTasks.columns.next') }}</span><span>{{ $t('scheduledTasks.columns.state') }}</span><span />
        </div>
        <ErrorState v-if="state === 'error'" :title="$t('scheduledTasks.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
        <div v-else-if="state === 'pending'" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
        <div v-else-if="!items.length" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('scheduledTasks.empty') }}</div>
        <div v-for="task in items" :key="task.id" class="rmm-list__row rmm-list__row--dense grid gap-4 items-center px-5 border-b border-(--border) text-ui" :class="cols" data-test="task-row">
          <NuxtLink :to="`/scheduled-tasks/${task.id}`" class="font-medium truncate">{{ task.name }}</NuxtLink>
          <span class="text-(--text-2) truncate" :data-label="$t('scheduledTasks.columns.script')">{{ task.script_name }}</span>
          <span class="flex flex-col" :data-label="$t('scheduledTasks.columns.recurrence')"><span class="font-mono">{{ task.cron }}</span><span class="text-small text-(--text-3)">{{ task.timezone }}</span></span>
          <span class="text-(--text-2)" :data-label="$t('scheduledTasks.columns.next')">{{ task.next_run_at ? formatInZone(task.next_run_at, task.timezone, locale) : '—' }}</span>
          <span :data-label="$t('scheduledTasks.columns.state')">
            <span class="rmm-pill" :class="task.enabled ? 'bg-(--ok-soft) text-(--ok)' : 'bg-(--surface-2) text-(--text-2)'">{{ $t(task.enabled ? 'scheduledTasks.enabled' : 'scheduledTasks.paused') }}</span>
          </span>
          <span class="rmm-list__actions flex justify-end gap-1">
            <RmmMoreMenu v-if="can('run_commands')" :items="rowMenu(task)" :label="t('common.moreNamed', { name: task.name })" trigger-class="size-11 min-[960px]:size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" />
          </span>
        </div>
      </div>
    </div>

    <RmmModal
      v-model:open="deleteOpen"
      icon="delete"
      danger
      width="480px"
      :title="$t('scheduledTasks.deleteTitle', { name: deleting?.name ?? '' })"
      :description="$t('scheduledTasks.deleteDescription')"
      :primary-label="$t('scheduledTasks.deleteAction')"
      :primary-disabled="deletePending"
      @primary="remove"
    >
      <FormError :message="deleteError" />
    </RmmModal>
  </div>
</template>
