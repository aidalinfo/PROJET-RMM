<script setup lang="ts">
// Tâche planifiée (issue #98) : script de la bibliothèque, machines ou groupe, contexte explicite,
// récurrence cron dans un fuseau, délai de rattrapage des machines hors ligne, fenêtre de maintenance.
// Création (`task` absent) ou remplacement (`PUT`) d'une tâche existante.
import type { Schemas } from '@rmm/api-client'

import { type Machine, useMachines } from '~/composables/useMachines'
import { useMachineGroups } from '~/composables/useMachineGroups'
import { apiErrorKey } from '~/utils/api-errors'
import { CONTEXTS } from '~/utils/execution-state'
import { browserTimeZone } from '~/utils/packages'
import { CATCHUP_CHOICES, CRON_PRESETS, MAX_TIMEOUT_SECS, cronLooksValid } from '~/utils/scheduled-tasks'

type Task = Schemas['ScheduledTaskDto']
type Context = Schemas['ExecContextDto']

const props = defineProps<{ task?: Task | null }>()
const emit = defineEmits<{ saved: [task: Task] }>()

const { t } = useI18n()
const api = useRmmClient()
const { groups } = useMachineGroups()
const { machines: known, resolve } = useMachines()

const name = ref(props.task?.name ?? '')
const scripts = ref<Schemas['ScriptDto'][]>([])
const scriptId = ref(props.task?.script_id ?? '')
const targetMode = ref<string>(props.task?.group_id ? 'group' : 'machines')
const selected = ref<Machine[]>([])
const groupId = ref(props.task?.group_id ?? '')
const context = ref<Context | null>(props.task?.context ?? null)
const cron = ref(props.task?.cron ?? '0 3 * * *')
const timezone = ref(props.task?.timezone ?? browserTimeZone())
const catchup = ref<number>(props.task?.catchup_minutes ?? 24 * 60)
const timeoutSecs = ref<number>(props.task?.timeout_secs ?? 600)
const windows = ref<Schemas['MaintenanceWindowDto'][]>([])
const windowId = ref(props.task?.maintenance_window_id ?? '')
const enabled = ref(props.task?.enabled ?? true)

const targetOptions = computed(() => [
  { value: 'machines', label: t('scheduledTasks.form.targetMachines'), icon: 'devices' },
  { value: 'group', label: t('scheduledTasks.form.targetGroup'), icon: 'folder' },
])
const contextIcon: Record<Context, string> = { system: 'shield', logged_on_user: 'person' }
// Un délai déjà enregistré hors des choix proposés reste sélectionnable.
const catchupChoices = computed(() => (CATCHUP_CHOICES.includes(catchup.value) ? CATCHUP_CHOICES : [...CATCHUP_CHOICES, catchup.value].sort((a, b) => a - b)))
function catchupLabel(minutes: number): string {
  if (minutes === 0) return t('scheduledTasks.form.catchupNone')
  if (minutes % (24 * 60) === 0) return t('scheduledTasks.form.catchupDays', { n: minutes / (24 * 60) })
  if (minutes % 60 === 0) return t('scheduledTasks.form.catchupHours', { n: minutes / 60 })
  return t('scheduledTasks.form.catchupMinutes', { n: minutes })
}

async function loadScripts() {
  try {
    const { data } = await api.GET('/scripts', { params: { query: { limit: 200 } } })
    scripts.value = data?.items ?? []
  } catch {
    // Bibliothèque injoignable : la liste reste vide, le formulaire ne peut pas être envoyé.
    scripts.value = []
  }
}
async function loadWindows() {
  try {
    const { data } = await api.GET('/maintenance-windows', { params: { query: { limit: 200 } } })
    windows.value = data?.items ?? []
  } catch {
    windows.value = []
  }
}
async function loadSelection() {
  const ids = props.task?.machine_ids ?? []
  if (!ids.length) return
  await resolve(ids)
  selected.value = ids.map((id) => known.value[id]).filter((m): m is Machine => !!m)
}
onMounted(() => Promise.all([loadScripts(), loadWindows(), loadSelection()]))

const problems = computed(() => {
  const list: string[] = []
  if (!name.value.trim()) list.push('name')
  if (!scriptId.value) list.push('script')
  if (targetMode.value === 'machines' ? selected.value.length === 0 : !groupId.value) list.push('target')
  if (!context.value) list.push('context')
  if (!cronLooksValid(cron.value)) list.push('cron')
  if (!timezone.value.trim()) list.push('timezone')
  if (!Number.isInteger(timeoutSecs.value) || timeoutSecs.value < 1 || timeoutSecs.value > MAX_TIMEOUT_SECS) list.push('timeout')
  return list
})
const showProblems = ref(false)
const pending = ref(false)
const errorText = ref<string | null>(null)

async function submit() {
  showProblems.value = true
  if (problems.value.length || pending.value || !context.value) return
  pending.value = true
  errorText.value = null
  const body: Schemas['ScheduledTaskInputDto'] = {
    name: name.value.trim(),
    script_id: scriptId.value,
    group_id: targetMode.value === 'group' ? groupId.value : null,
    machine_ids: targetMode.value === 'machines' ? selected.value.map((m) => m.id) : [],
    context: context.value,
    cron: cron.value.trim(),
    timezone: timezone.value.trim(),
    catchup_minutes: catchup.value,
    timeout_secs: timeoutSecs.value,
    maintenance_window_id: windowId.value || null,
    enabled: enabled.value,
  }
  try {
    const res = props.task
      ? await api.PUT('/scheduled-tasks/{id}', { params: { path: { id: props.task.id } }, body })
      : await api.POST('/scheduled-tasks', { body })
    if (res.error || !res.data) {
      const code = (res.error as { code?: unknown } | undefined)?.code
      errorText.value = t(code === 'invalid' ? 'scheduledTasks.form.errors.invalid' : apiErrorKey(res.error))
      return
    }
    emit('saved', res.data)
  } catch (e) {
    errorText.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <form class="rmm-card p-6 flex flex-col gap-[22px]" @submit.prevent="submit">
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ t('scheduledTasks.form.name') }}</span>
      <input v-model="name" class="rmm-input" autocomplete="off" data-test="name">
      <span v-if="showProblems && problems.includes('name')" class="text-small text-(--err)">{{ t('scheduledTasks.form.problems.name') }}</span>
    </label>

    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ t('scheduledTasks.form.script') }}</span>
      <select v-model="scriptId" class="rmm-input cursor-pointer" data-test="script">
        <option value="" disabled>{{ t('scheduledTasks.form.chooseScript') }}</option>
        <option v-for="s in scripts" :key="s.id" :value="s.id">{{ s.name }} · {{ t(`executions.shell.${s.shell}`) }}</option>
      </select>
      <span v-if="!scripts.length" class="text-small text-(--text-2)">{{ t('executions.launch.libraryEmpty') }}</span>
      <span v-if="showProblems && problems.includes('script')" class="text-small text-(--err)">{{ t('scheduledTasks.form.problems.script') }}</span>
    </label>

    <div class="flex flex-col gap-2">
      <span class="rmm-label">{{ t('scheduledTasks.form.target') }}</span>
      <SegmentedControl v-model="targetMode" :options="targetOptions" class="self-start" />
      <MachinePicker v-if="targetMode === 'machines'" v-model="selected" />
      <template v-else>
        <select v-model="groupId" class="rmm-input cursor-pointer" data-test="group">
          <option value="" disabled>{{ t('scheduledTasks.form.chooseGroup') }}</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
        <span class="text-small text-(--text-2)">{{ t('scheduledTasks.form.groupHelp') }}</span>
      </template>
      <span v-if="showProblems && problems.includes('target')" class="text-small text-(--err)">{{ t('scheduledTasks.form.problems.target') }}</span>
    </div>

    <div class="flex flex-col gap-2">
      <span class="rmm-label">{{ t('executions.launch.context') }}</span>
      <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5" role="radiogroup" :aria-label="t('executions.launch.context')">
        <button
          v-for="c in CONTEXTS"
          :key="c"
          type="button"
          role="radio"
          :aria-checked="context === c"
          class="flex items-start gap-3 p-3 rounded-(--radius-sm) border text-left cursor-pointer"
          :class="context === c ? 'border-(--accent) bg-(--accent-soft)' : 'border-(--border) bg-(--surface) hover:bg-(--surface-2)'"
          :data-context="c"
          @click="context = c"
        >
          <RmmIcon :name="contextIcon[c]" :size="20" :class="context === c ? 'text-(--accent-strong)' : 'text-(--text-2)'" />
          <span class="flex flex-col gap-0.5">
            <span class="font-semibold text-ui">{{ t(`executions.context.${c}`) }}</span>
            <span class="text-small text-(--text-2)">{{ t(`executions.context.${c}Help`) }}</span>
          </span>
        </button>
      </div>
      <span v-if="showProblems && problems.includes('context')" class="text-small text-(--err)">{{ t('executions.context.required') }}</span>
    </div>

    <div class="flex flex-col gap-2">
      <span class="rmm-label">{{ t('scheduledTasks.form.recurrence') }}</span>
      <div class="flex flex-wrap gap-2">
        <button
          v-for="p in CRON_PRESETS"
          :key="p.key"
          type="button"
          class="rmm-btn h-8! text-ui"
          :class="cron.trim() === p.cron ? 'border-(--accent)! text-(--accent-strong)' : ''"
          :data-preset="p.key"
          @click="cron = p.cron"
        >
          {{ t(`scheduledTasks.presets.${p.key}`) }}
        </button>
      </div>
      <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
        <label class="flex flex-col gap-1.5">
          <span class="text-small text-(--text-2)">{{ t('scheduledTasks.form.cron') }}</span>
          <input v-model="cron" class="rmm-input font-mono" autocomplete="off" spellcheck="false" data-test="cron">
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="text-small text-(--text-2)">{{ t('scheduledTasks.form.timezone') }}</span>
          <input v-model="timezone" class="rmm-input font-mono" autocomplete="off" spellcheck="false" data-test="timezone">
        </label>
      </div>
      <span class="text-small text-(--text-2)">{{ t('scheduledTasks.form.cronHelp') }}</span>
      <span v-if="showProblems && problems.includes('cron')" class="text-small text-(--err)">{{ t('scheduledTasks.form.problems.cron') }}</span>
      <span v-if="showProblems && problems.includes('timezone')" class="text-small text-(--err)">{{ t('scheduledTasks.form.problems.timezone') }}</span>
    </div>

    <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ t('scheduledTasks.form.catchup') }}</span>
        <select v-model.number="catchup" class="rmm-input cursor-pointer" data-test="catchup">
          <option v-for="m in catchupChoices" :key="m" :value="m">{{ catchupLabel(m) }}</option>
        </select>
        <span class="text-small text-(--text-2)">{{ t('scheduledTasks.form.catchupHelp') }}</span>
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ t('scheduledTasks.form.window') }}</span>
        <select v-model="windowId" class="rmm-input cursor-pointer" data-test="window">
          <option value="">{{ t('scheduledTasks.form.noWindow') }}</option>
          <option v-for="w in windows" :key="w.id" :value="w.id">{{ w.name }} · {{ w.start_time }} · {{ w.timezone }}</option>
        </select>
        <span class="text-small text-(--text-2)">{{ t('scheduledTasks.form.windowHelp') }}</span>
      </label>
    </div>

    <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ t('executions.launch.timeout') }}</span>
        <input v-model.number="timeoutSecs" type="number" min="1" :max="MAX_TIMEOUT_SECS" step="1" class="rmm-input font-mono" data-test="timeout">
        <span class="text-small" :class="showProblems && problems.includes('timeout') ? 'text-(--err)' : 'text-(--text-2)'">{{ t('scheduledTasks.form.timeoutHelp') }}</span>
      </label>
      <div class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ t('scheduledTasks.form.state') }}</span>
        <div class="flex items-center gap-2.5 h-9">
          <RmmCheckbox :checked="enabled" :label="t('scheduledTasks.form.enabled')" data-test="enabled" @toggle="enabled = !enabled" />
          <span class="text-ui">{{ t('scheduledTasks.form.enabled') }}</span>
        </div>
      </div>
    </div>

    <FormError :message="errorText" />
    <div class="flex justify-end gap-2">
      <NuxtLink to="/scheduled-tasks" class="rmm-btn no-underline hover:no-underline">{{ t('common.cancel') }}</NuxtLink>
      <button type="submit" class="rmm-btn rmm-btn--primary" :disabled="pending" data-test="submit">
        <RmmIcon name="event-repeat" :size="18" />{{ task ? t('scheduledTasks.form.save') : t('scheduledTasks.form.create') }}
      </button>
    </div>
  </form>
</template>
