<script setup lang="ts">
// Lancement d'un script (lot 2) : maquette « Exécuter un script », corrigée sur deux points.
// - Le contexte d'exécution n'a pas de valeur par défaut : SYSTEM ou utilisateur connecté est choisi
//   explicitement et affiché en clair avant l'envoi (lot 2 critère 4, CDC C.6).
// - Une machine hors ligne est signalée comme telle et rien n'est mis en file d'attente (critère 5,
//   écart E16) : le serveur la marque `offline` et l'audite ; la console l'annonce avant et après.
// - Paramètres (#97) : variables d'environnement du script ; une valeur secrète est saisie masquée et
//   n'est jamais conservée.
import type { Schemas } from '@rmm/api-client'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

import FormError from '~/components/FormError.vue'
import MachinePicker from '~/components/MachinePicker.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import { useCapabilities } from '~/composables/useCapabilities'
import { type Machine, useMachines } from '~/composables/useMachines'
import { CONTEXTS, SHELLS } from '~/utils/execution-state'
import { errorCode, useRmmClient } from '~/utils/rmm-client'
import { type InlineParameter, MAX_PARAMETERS, initialValues, inlineParameters, libraryParameters, nameProblem } from '~/utils/script-parameters'

type Shell = Schemas['ShellDto']
type Context = Schemas['ExecContextDto']
type Script = Schemas['ScriptDto']

const props = withDefaults(
  defineProps<{
    /** Sélection reçue (paramètre `?machines=` ou liste des appareils). */
    initialMachineIds?: string[]
    /** Script de la bibliothèque présélectionné (`?script=`). */
    initialScriptId?: string | null
    /** Machine imposée (onglet du détail d'appareil) : pas de sélecteur. */
    fixedMachineId?: string | null
  }>(),
  { initialMachineIds: () => [], initialScriptId: null, fixedMachineId: null },
)
const emit = defineEmits<{ started: [created: Schemas['CreatedExecutionDto']] }>()

const MAX_TIMEOUT = 86_400

const { t } = useI18n()
const client = useRmmClient()
const { has, capabilities } = useCapabilities()
const { machines, resolve } = useMachines()

const selected = ref<Machine[]>([])
const source = ref<'inline' | 'library'>('inline')
const shell = ref<Shell>('powershell')
const body = ref('')
const scripts = ref<Script[]>([])
const scriptId = ref<string | null>(null)
const context = ref<Context | null>(null)
const timeoutSecs = ref(300)
const pending = ref(false)
const error = ref<string | null>(null)

async function loadSelection() {
  const ids = props.fixedMachineId ? [props.fixedMachineId] : props.initialMachineIds
  if (!ids.length) return
  await resolve(ids)
  selected.value = ids.map((id) => machines.value[id]).filter((m): m is Machine => !!m)
}

async function loadScripts() {
  try {
    const { data } = await client.GET('/scripts', { params: { query: { limit: 200 } } })
    scripts.value = data?.items ?? []
  } catch {
    // Bibliothèque injoignable : le mode « script en clair » reste disponible.
    scripts.value = []
  }
  if (props.initialScriptId && scripts.value.some((s) => s.id === props.initialScriptId)) {
    source.value = 'library'
    scriptId.value = props.initialScriptId
  }
}

onMounted(() => Promise.all([loadSelection(), loadScripts()]))
watch(() => [props.fixedMachineId, props.initialMachineIds.join(',')], loadSelection)

const libraryScript = computed(() => scripts.value.find((s) => s.id === scriptId.value) ?? null)

// Paramètres : valeurs des paramètres déclarés (bibliothèque), lignes libres (script en clair).
const values = ref<Record<string, string>>({})
const inlineRows = ref<InlineParameter[]>([])
watch(libraryScript, (script) => {
  values.value = initialValues(script?.parameters ?? [])
}, { immediate: true })
const parameters = computed(() =>
  source.value === 'library' ? libraryParameters(libraryScript.value?.parameters ?? [], values.value) : inlineParameters(inlineRows.value),
)
function inlineProblem(index: number): string | null {
  const names = inlineRows.value.map((r) => r.name.trim())
  const problem = nameProblem(names[index] ?? '', names.filter((_, j) => j !== index))
  return problem ? t(`scripts.parameters.problems.${problem}`) : null
}
function addInlineRow() {
  if (inlineRows.value.length < MAX_PARAMETERS) inlineRows.value.push({ name: '', value: '', secret: false })
}
const effectiveShell = computed<Shell>(() => (source.value === 'library' ? (libraryScript.value?.shell ?? shell.value) : shell.value))

/** Copie le script de la bibliothèque dans l'éditeur : l'exécution ne citera plus la bibliothèque. */
function editCopy() {
  if (!libraryScript.value) return
  shell.value = libraryScript.value.shell
  body.value = libraryScript.value.body
  // Les paramètres déclarés deviennent des lignes libres (les secrets restent à saisir).
  inlineRows.value = (libraryScript.value.parameters ?? []).map((p) => ({ name: p.name, value: values.value[p.name] ?? '', secret: p.secret ?? false }))
  scriptId.value = null
  source.value = 'inline'
}

const offlineSelected = computed(() => selected.value.filter((m) => m.status !== 'online'))
const timeoutValid = computed(() => Number.isInteger(timeoutSecs.value) && timeoutSecs.value >= 1 && timeoutSecs.value <= MAX_TIMEOUT)
const scriptValid = computed(() => (source.value === 'library' ? !!libraryScript.value : body.value.trim().length > 0))
const canRun = computed(() => has('run_commands'))
const ready = computed(
  () => canRun.value && selected.value.length > 0 && context.value !== null && scriptValid.value && parameters.value !== null && timeoutValid.value && !pending.value,
)

const contextNotice = computed(() => {
  if (!context.value) return t('executions.context.required')
  const name = t(`executions.context.${context.value}`)
  return selected.value.length > 1 ? t('executions.context.noticeMany', { context: name, count: selected.value.length }) : t('executions.context.noticeOne', { context: name })
})

const primaryLabel = computed(() => (selected.value.length > 1 ? t('executions.launch.runMany', { count: selected.value.length }) : t('executions.launch.run')))

function launchErrorKey(code: string | undefined): string {
  switch (code) {
    case 'invalid':
      return 'executions.errors.invalid'
    case 'not_found':
      return 'executions.errors.notFound'
    case 'forbidden':
      return 'executions.errors.forbidden'
    case 'ai_session_open':
      return 'executions.errors.aiSessionOpen'
    default:
      return 'executions.errors.generic'
  }
}

async function submit() {
  if (!ready.value || !context.value) return
  pending.value = true
  error.value = null
  const request: Schemas['NewExecutionDto'] = {
    machine_ids: selected.value.map((m) => m.id),
    context: context.value,
    timeout_secs: timeoutSecs.value,
  }
  if (parameters.value?.length) request.parameters = parameters.value
  if (source.value === 'library' && libraryScript.value) request.script_id = libraryScript.value.id
  else {
    request.shell = shell.value
    request.script = body.value
  }
  try {
    const { data, error: err } = await client.POST('/executions', { body: request })
    if (!data) {
      error.value = t(launchErrorKey(errorCode(err)))
      return
    }
    // Les valeurs secrètes ne restent pas dans le formulaire.
    if (source.value === 'library') values.value = initialValues(libraryScript.value?.parameters ?? [])
    inlineRows.value = inlineRows.value.map((r) => (r.secret ? { ...r, value: '' } : r))
    emit('started', data)
  } catch {
    error.value = t('executions.errors.generic')
  } finally {
    pending.value = false
  }
}

const contextIcon: Record<Context, string> = { system: 'shield', logged_on_user: 'person' }
</script>

<template>
  <form class="flex flex-col gap-[18px]" @submit.prevent="submit">
    <div v-if="capabilities && !canRun" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" role="note" data-test="no-capability">
      <RmmIcon name="lock" :size="18" class="text-(--warn)" />
      <span>{{ t('executions.launch.notAllowed') }}</span>
    </div>

    <div v-if="!fixedMachineId" class="flex flex-col gap-2">
      <span class="rmm-label">{{ t('executions.launch.machines') }}</span>
      <MachinePicker v-model="selected" />
    </div>

    <div class="flex flex-col gap-2">
      <span class="rmm-label">{{ t('executions.launch.source') }}</span>
      <div class="flex gap-0.5 p-[3px] rounded-[calc(var(--radius-sm)+3px)] bg-(--surface-2) self-start" role="radiogroup">
        <button
          v-for="s in (['inline', 'library'] as const)"
          :key="s"
          type="button"
          role="radio"
          :aria-checked="source === s"
          class="flex items-center gap-1.5 h-11 min-[960px]:h-8 px-3.5 rounded-(--radius-sm) font-medium cursor-pointer"
          :class="source === s ? 'bg-(--surface) text-(--text) shadow-(--shadow-sm)' : 'bg-transparent text-(--text-2)'"
          :data-source="s"
          @click="source = s"
        >
          <RmmIcon :name="s === 'inline' ? 'edit-note' : 'library-books'" :size="17" />{{ t(`executions.launch.sources.${s}`) }}
        </button>
      </div>
    </div>

    <template v-if="source === 'inline'">
      <div class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('executions.launch.shell') }}</span>
        <!-- Au téléphone (#125, point 19) : deux par ligne, « Bash » ne tombe plus seul sur une 2e ligne. -->
        <div class="flex gap-0.5 p-[3px] rounded-[calc(var(--radius-sm)+3px)] bg-(--surface-2) self-start flex-wrap max-sm:grid max-sm:grid-cols-2 max-sm:self-stretch" role="radiogroup" data-test="shell-choice">
          <button
            v-for="s in SHELLS"
            :key="s"
            type="button"
            role="radio"
            :aria-checked="shell === s"
            class="flex items-center gap-1.5 h-11 min-[960px]:h-8 px-3.5 rounded-(--radius-sm) font-medium cursor-pointer max-sm:justify-center"
            :class="shell === s ? 'bg-(--surface) text-(--text) shadow-(--shadow-sm)' : 'bg-transparent text-(--text-2)'"
            :data-shell="s"
            @click="shell = s"
          >
            <RmmIcon name="terminal" :size="17" />{{ t(`executions.shell.${s}`) }}
          </button>
        </div>
      </div>
      <label class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('executions.launch.script') }}</span>
        <textarea
          v-model="body"
          spellcheck="false"
          class="h-[170px] px-3 py-2.5 resize-y rounded-(--radius-sm) border border-(--border) bg-(--surface) outline-none font-mono text-ui leading-[1.55] focus:border-(--accent) focus:shadow-[0_0_0_3px_var(--accent-soft)]"
          :placeholder="t('executions.launch.scriptPlaceholder')"
          data-test="script-body"
        />
      </label>
      <div class="flex flex-col gap-2" data-test="inline-parameters">
        <div class="flex items-center gap-2">
          <span class="rmm-label flex-1">{{ t('scripts.parameters.title') }}</span>
          <button type="button" class="rmm-btn rmm-btn--ghost h-8!" :disabled="inlineRows.length >= MAX_PARAMETERS" data-test="add-inline-parameter" @click="addInlineRow">
            <RmmIcon name="add" :size="16" />{{ t('scripts.parameters.add') }}
          </button>
        </div>
        <div v-for="(row, i) in inlineRows" :key="i" class="flex flex-col gap-1">
          <div class="flex gap-2 items-center">
            <input v-model="row.name" class="rmm-input font-mono w-[180px] min-w-0" :placeholder="t('scripts.parameters.name')" :aria-label="t('scripts.parameters.name')" maxlength="64" data-test="inline-parameter-name">
            <input v-model="row.value" class="rmm-input flex-1 min-w-0" :type="row.secret ? 'password' : 'text'" autocomplete="new-password" :placeholder="t('scripts.parameters.value')" :aria-label="t('scripts.parameters.value')" data-test="inline-parameter-value">
            <label class="flex items-center gap-1.5 text-ui whitespace-nowrap">
              <input v-model="row.secret" type="checkbox" data-test="inline-parameter-secret">{{ t('scripts.parameters.secret') }}
            </label>
            <button type="button" class="size-11 min-[960px]:size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" :title="t('scripts.parameters.remove')" :aria-label="t('scripts.parameters.remove')" data-test="remove-inline-parameter" @click="inlineRows.splice(i, 1)">
              <RmmIcon name="close" :size="16" />
            </button>
          </div>
          <span v-if="row.name.trim() && inlineProblem(i)" class="text-small text-(--err)">{{ inlineProblem(i) }}</span>
        </div>
      </div>
    </template>

    <template v-else>
      <label class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('executions.launch.libraryScript') }}</span>
        <select v-model="scriptId" class="rmm-input cursor-pointer" data-test="library-select">
          <option :value="null" disabled>{{ t('executions.launch.chooseScript') }}</option>
          <option v-for="s in scripts" :key="s.id" :value="s.id">{{ s.name }}</option>
        </select>
      </label>
      <div v-if="!scripts.length" class="text-ui text-(--text-2)">{{ t('executions.launch.libraryEmpty') }}</div>
      <div v-if="libraryScript" class="flex flex-col gap-2">
        <div class="flex items-center gap-2 text-ui text-(--text-2)">
          <span class="rmm-pill bg-(--surface-2) text-(--text)">{{ t(`executions.shell.${libraryScript.shell}`) }}</span>
          <span class="flex-1 truncate">{{ libraryScript.description }}</span>
          <button type="button" class="rmm-btn rmm-btn--ghost h-8!" data-test="edit-copy" @click="editCopy">
            <RmmIcon name="edit" :size="16" />{{ t('executions.launch.editCopy') }}
          </button>
        </div>
        <pre class="m-0 max-h-[170px] overflow-auto px-3 py-2.5 rounded-(--radius-sm) bg-(--surface-2) font-mono text-ui leading-[1.55] whitespace-pre-wrap">{{ libraryScript.body }}</pre>
      </div>
      <div v-if="libraryScript?.parameters?.length" class="flex flex-col gap-2.5" data-test="library-parameters">
        <span class="rmm-label">{{ t('scripts.parameters.title') }}</span>
        <label v-for="p in libraryScript.parameters" :key="p.name" class="flex flex-col gap-1" :data-parameter="p.name">
          <span class="flex items-center gap-2 text-ui">
            <span class="font-mono font-semibold">{{ p.name }}</span>
            <span v-if="p.secret" class="rmm-pill bg-(--warn-soft) text-(--warn)">{{ t('scripts.parameters.secret') }}</span>
            <span v-else-if="p.default == null" class="text-small text-(--text-2)">{{ t('scripts.parameters.required') }}</span>
            <span class="flex-1 truncate text-(--text-2)">{{ p.description }}</span>
          </span>
          <input
            v-model="values[p.name]"
            class="rmm-input"
            :type="p.secret ? 'password' : 'text'"
            autocomplete="new-password"
            :placeholder="p.default != null ? t('scripts.parameters.defaultValue', { value: p.default }) : ''"
            data-test="parameter-value"
          >
        </label>
        <span v-if="libraryScript.parameters.some((p) => p.secret)" class="text-small text-(--text-2)">{{ t('scripts.parameters.secretHelp') }}</span>
      </div>
    </template>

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
    </div>

    <label class="flex flex-col gap-2 max-w-[260px]">
      <span class="rmm-label">{{ t('executions.launch.timeout') }}</span>
      <input v-model.number="timeoutSecs" type="number" min="1" :max="MAX_TIMEOUT" step="1" class="rmm-input font-mono" data-test="timeout">
      <span class="text-small" :class="timeoutValid ? 'text-(--text-3)' : 'text-(--err)'">{{ t('executions.launch.timeoutHelp') }}</span>
    </label>

    <div class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) text-ui" :class="context ? 'bg-(--accent-soft)' : 'bg-(--surface-2)'" role="note" data-test="context-notice">
      <RmmIcon name="info" :size="18" :class="context ? 'text-(--accent-strong)' : 'text-(--text-2)'" />
      <span>{{ contextNotice }}</span>
    </div>

    <div v-if="offlineSelected.length" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" role="alert" data-test="offline-warning">
      <RmmIcon name="cloud-off" :size="18" class="text-(--warn)" />
      <span>{{ t('executions.launch.offlineWarning', { names: offlineSelected.map((m) => m.hostname).join(', '), count: offlineSelected.length }) }}</span>
    </div>

    <FormError :message="error" />

    <div class="flex justify-end">
      <button type="submit" class="rmm-btn rmm-btn--primary" :disabled="!ready" data-test="run">
        <RmmIcon name="play-arrow" :size="18" />{{ primaryLabel }}
      </button>
    </div>
  </form>
</template>
