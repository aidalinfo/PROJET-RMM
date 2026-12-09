<script setup lang="ts">
// Bibliothèque de scripts réutilisables (lot 2) : liste, ajout, modification, suppression (capacité
// `manage_scripts`) et lancement (capacité `run_commands`, l'écran de lancement reçoit le script).
// Boîtes au style de la maquette (RmmModal).
import type { Schemas } from '@rmm/api-client'
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'

import ErrorState from '~/components/ErrorState.vue'
import FormError from '~/components/FormError.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import RmmModal from '~/components/RmmModal.vue'
import RmmMoreMenu from '~/components/RmmMoreMenu.vue'
import { useCapabilities } from '~/composables/useCapabilities'
import { SHELLS, type Shell } from '~/utils/execution-state'
import type { MoreMenuItem } from '~/utils/more-menu'
import { errorCode, useRmmClient } from '~/utils/rmm-client'
import { MAX_PARAMETERS, type ParameterSpec, declaredParameters, nameProblem, sameParameters } from '~/utils/script-parameters'

type Script = Schemas['ScriptDto']

// `newInHeader` : la page place « Nouveau script » dans son en-tête (bouton principal en haut à droite de
// chaque page, #125) et ouvre le formulaire par `openNew` ; la bibliothèque n'affiche alors pas le sien.
const props = defineProps<{ newInHeader?: boolean }>()
const emit = defineEmits<{ run: [script: Script] }>()
const { t, locale } = useI18n()
const client = useRmmClient()
const { has } = useCapabilities()

const scripts = ref<Script[]>([])
const loading = ref(true)
const failed = ref(false)
const notice = ref<string | null>(null)

async function load() {
  loading.value = true
  try {
    const all: Script[] = []
    let offset: number | undefined
    for (;;) {
      const { data, error } = await client.GET('/scripts', { params: { query: { limit: 200, offset } } })
      if (!data) {
        failed.value = !!error
        break
      }
      failed.value = false
      all.push(...data.items)
      if (data.next_offset === undefined || data.next_offset === null) break
      offset = data.next_offset
    }
    scripts.value = all.sort((a, b) => a.name.localeCompare(b.name))
  } catch {
    // API injoignable : état d'erreur avec « Réessayer ».
    failed.value = true
  } finally {
    loading.value = false
  }
}
onMounted(load)

const canManage = computed(() => has('manage_scripts'))
const canRun = computed(() => has('run_commands'))
// Au téléphone, au-delà de 2 actions (exécuter, modifier, supprimer), modifier et supprimer passent derrière
// « ⋯ » dans le pied de la fiche (#125), menu commun (`RmmMoreMenu`, arbitrage 5) ; au bureau, les trois
// boutons restent affichés.
const actionsOverflow = computed(() => canRun.value && canManage.value)
function rowMenu(s: Script): MoreMenuItem[] {
  return [
    { label: t('scripts.edit'), icon: 'i-material-symbols-edit-outline-rounded', test: 'more-edit-script', onSelect: () => openEdit(s) },
    {
      label: t('scripts.delete'),
      icon: 'i-material-symbols-delete-outline-rounded',
      danger: true,
      test: 'more-delete-script',
      onSelect: () => {
        toDelete.value = s
        deleteError.value = null
      },
    },
  ]
}
const dateFmt = computed(() => new Intl.DateTimeFormat(locale.value === 'en' ? 'en-GB' : 'fr-FR', { dateStyle: 'medium' }))

// Boîte d'ajout et de modification.
const editorOpen = ref(false)
const editing = ref<Script | null>(null)
interface ParameterRow {
  name: string
  description: string
  default: string
  secret: boolean
}
const form = ref<{ name: string; description: string; shell: Shell; body: string; parameters: ParameterRow[] }>({
  name: '',
  description: '',
  shell: 'powershell',
  body: '',
  parameters: [],
})
const saving = ref(false)
const formError = ref<string | null>(null)
// Paramètres déclarés (#97) : variables d'environnement que le script lit.
const declared = computed(() =>
  declaredParameters(form.value.parameters.map((p) => ({ name: p.name, description: p.description, default: p.default, secret: p.secret }))),
)
const formValid = computed(() => form.value.name.trim().length > 0 && form.value.body.trim().length > 0 && declared.value !== null)

function rowProblem(index: number): string | null {
  const names = form.value.parameters.map((p) => p.name.trim())
  const problem = nameProblem(names[index] ?? '', names.filter((_, j) => j !== index))
  return problem ? t(`scripts.parameters.problems.${problem}`) : null
}
function addParameter() {
  if (form.value.parameters.length < MAX_PARAMETERS) form.value.parameters.push({ name: '', description: '', default: '', secret: false })
}
function rows(specs: ParameterSpec[]): ParameterRow[] {
  return specs.map((p) => ({ name: p.name, description: p.description ?? '', default: p.default ?? '', secret: p.secret ?? false }))
}

function openNew() {
  editing.value = null
  form.value = { name: '', description: '', shell: 'powershell', body: '', parameters: [] }
  formError.value = null
  editorOpen.value = true
}
function openEdit(script: Script) {
  editing.value = script
  form.value = { name: script.name, description: script.description, shell: script.shell, body: script.body, parameters: rows(script.parameters ?? []) }
  formError.value = null
  editorOpen.value = true
}

function saveErrorKey(code: string | undefined): string {
  if (code === 'conflict') return 'scripts.errors.conflict'
  if (code === 'invalid') return 'scripts.errors.invalid'
  if (code === 'forbidden') return 'scripts.errors.forbidden'
  return 'scripts.errors.generic'
}

async function save() {
  if (!formValid.value || saving.value) return
  saving.value = true
  formError.value = null
  const value = {
    name: form.value.name.trim(),
    description: form.value.description.trim(),
    shell: form.value.shell,
    body: form.value.body,
    parameters: declared.value ?? [],
  }
  try {
    if (editing.value) {
      const before = editing.value
      const patch: Schemas['ScriptPatchDto'] = {}
      if (value.name !== before.name) patch.name = value.name
      if (value.description !== before.description) patch.description = value.description
      if (value.shell !== before.shell) patch.shell = value.shell
      if (value.body !== before.body) patch.body = value.body
      if (!sameParameters(value.parameters, before.parameters ?? [])) patch.parameters = value.parameters
      const { data, error } = await client.PATCH('/scripts/{id}', { params: { path: { id: before.id } }, body: patch })
      if (!data) {
        formError.value = t(saveErrorKey(errorCode(error)))
        return
      }
      notice.value = t('scripts.updated', { name: data.name })
    } else {
      const { data, error } = await client.POST('/scripts', { body: value })
      if (!data) {
        formError.value = t(saveErrorKey(errorCode(error)))
        return
      }
      notice.value = t('scripts.created', { name: data.name })
    }
    editorOpen.value = false
    await load()
  } catch {
    formError.value = t('scripts.errors.generic')
  } finally {
    saving.value = false
  }
}

// Suppression.
const toDelete = ref<Script | null>(null)
const deleteOpen = computed({
  get: () => toDelete.value !== null,
  set: (v: boolean) => {
    if (!v) toDelete.value = null
  },
})
const deleteError = ref<string | null>(null)
async function confirmDelete() {
  const script = toDelete.value
  if (!script) return
  deleteError.value = null
  try {
    const { error, response } = await client.DELETE('/scripts/{id}', { params: { path: { id: script.id } } })
    if (!response.ok) {
      deleteError.value = t(saveErrorKey(errorCode(error)))
      return
    }
    toDelete.value = null
    notice.value = t('scripts.deleted', { name: script.name })
    await load()
  } catch {
    deleteError.value = t('scripts.errors.generic')
  }
}
const cols = 'grid-cols-[minmax(260px,2fr)_120px_140px_auto]'
defineExpose({ openNew, canManage })
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="flex items-center gap-3 flex-wrap">
      <span class="text-ui text-(--text-2)">{{ t('scripts.count', { count: scripts.length }) }}</span>
      <span class="flex-1" />
      <button v-if="canManage && !props.newInHeader" type="button" class="rmm-btn rmm-btn--primary" data-test="new-script" @click="openNew">
        <RmmIcon name="add" :size="18" />{{ t('scripts.new') }}
      </button>
    </div>
    <div v-if="notice" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--ok-soft) text-ui" role="status">
      <RmmIcon name="check-circle" :size="18" class="text-(--ok)" /><span>{{ notice }}</span>
    </div>

    <div class="rmm-card overflow-x-auto">
      <div class="min-w-[760px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
          <span>{{ t('scripts.columns.name') }}</span><span>{{ t('scripts.columns.shell') }}</span><span>{{ t('scripts.columns.updated') }}</span><span />
        </div>
        <ErrorState v-if="failed" :title="t('scripts.loadError')" @retry="load" />
        <div v-else-if="loading && !scripts.length" class="px-5 py-16 text-center text-(--text-2)">{{ t('common.loading') }}</div>
        <div v-else-if="!scripts.length" class="px-5 py-16 text-center text-(--text-2)">{{ t('scripts.empty') }}</div>
        <div v-for="s in scripts" :key="s.id" class="rmm-list__row grid gap-4 items-center px-5 py-3.5 border-b border-(--border)" :class="cols" :data-script="s.id">
          <div class="min-w-0 flex flex-col">
            <span class="rmm-list__title font-semibold truncate">{{ s.name }}</span>
            <span class="text-ui text-(--text-2) truncate">{{ s.description }}</span>
          </div>
          <span class="rmm-list__desktop" :data-label="t('scripts.columns.shell')"><span class="rmm-pill bg-(--surface-2) text-(--text)">{{ t(`executions.shell.${s.shell}`) }}</span></span>
          <span class="rmm-list__desktop text-ui text-(--text-2)" :data-label="t('scripts.columns.updated')">{{ dateFmt.format(new Date(s.updated_at)) }}</span>
          <span class="rmm-list__meta sm:hidden" data-test="script-meta">{{ t(`executions.shell.${s.shell}`) }} · {{ dateFmt.format(new Date(s.updated_at)) }}</span>
          <div class="rmm-list__actions flex gap-1 justify-end">
            <button v-if="canRun" type="button" class="rmm-btn h-8!" data-test="run-script" @click="emit('run', s)">
              <RmmIcon name="play-arrow" :size="18" />{{ t('scripts.run') }}
            </button>
            <RmmMoreMenu
              v-if="actionsOverflow"
              :items="rowMenu(s)"
              trigger-class="sm:hidden size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)"
            />
            <button type="button" class="size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" :class="actionsOverflow ? 'max-sm:hidden' : ''" :title="canManage ? t('scripts.edit') : t('scripts.view')" data-test="edit-script" @click="openEdit(s)">
              <RmmIcon :name="canManage ? 'edit' : 'visibility'" :size="18" />
            </button>
            <button v-if="canManage" type="button" class="size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--err-soft) hover:text-(--err)" :class="actionsOverflow ? 'max-sm:hidden' : ''" :title="t('scripts.delete')" data-test="delete-script" @click="toDelete = s; deleteError = null">
              <RmmIcon name="delete" :size="18" />
            </button>
          </div>
        </div>
      </div>
    </div>

    <RmmModal
      v-model:open="editorOpen"
      icon="code"
      width="580px"
      :title="editing ? (canManage ? t('scripts.editTitle') : t('scripts.viewTitle')) : t('scripts.newTitle')"
      :primary-label="editing ? t('common.save') : t('scripts.create')"
      :primary-disabled="!canManage || !formValid || saving"
      @primary="save"
    >
      <label class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('scripts.fields.name') }}</span>
        <input v-model="form.name" class="rmm-input" :readonly="!canManage" maxlength="200" data-test="script-name">
      </label>
      <label class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('scripts.fields.description') }}</span>
        <input v-model="form.description" class="rmm-input" :readonly="!canManage" :placeholder="t('scripts.fields.descriptionPlaceholder')" data-test="script-description">
      </label>
      <label class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('scripts.fields.shell') }}</span>
        <select v-model="form.shell" class="rmm-input cursor-pointer" :disabled="!canManage" data-test="script-shell">
          <option v-for="sh in SHELLS" :key="sh" :value="sh">{{ t(`executions.shell.${sh}`) }}</option>
        </select>
      </label>
      <label class="flex flex-col gap-2">
        <span class="rmm-label">{{ t('scripts.fields.body') }}</span>
        <textarea
          v-model="form.body"
          spellcheck="false"
          :readonly="!canManage"
          class="h-[220px] px-3 py-2.5 resize-y rounded-(--radius-sm) border border-(--border) bg-(--surface) outline-none font-mono text-ui leading-[1.55] focus:border-(--accent) focus:shadow-[0_0_0_3px_var(--accent-soft)]"
          data-test="script-body"
        />
      </label>
      <div class="flex flex-col gap-2" data-test="script-parameters">
        <div class="flex items-center gap-2">
          <span class="rmm-label flex-1">{{ t('scripts.parameters.title') }}</span>
          <button v-if="canManage" type="button" class="rmm-btn rmm-btn--ghost h-8!" :disabled="form.parameters.length >= MAX_PARAMETERS" data-test="add-parameter" @click="addParameter">
            <RmmIcon name="add" :size="16" />{{ t('scripts.parameters.add') }}
          </button>
        </div>
        <span class="text-small text-(--text-2)">{{ t('scripts.parameters.help') }}</span>
        <div v-for="(p, i) in form.parameters" :key="i" class="flex flex-col gap-1.5 p-2.5 rounded-(--radius-sm) border border-(--border)" :data-parameter="i">
          <div class="flex gap-2 items-center">
            <input v-model="p.name" class="rmm-input font-mono flex-1 min-w-0" :readonly="!canManage" :placeholder="t('scripts.parameters.name')" :aria-label="t('scripts.parameters.name')" maxlength="64" data-test="parameter-name">
            <label class="flex items-center gap-1.5 text-ui whitespace-nowrap">
              <input v-model="p.secret" type="checkbox" :disabled="!canManage" data-test="parameter-secret" @change="p.secret && (p.default = '')">{{ t('scripts.parameters.secret') }}
            </label>
            <button v-if="canManage" type="button" class="size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--err-soft) hover:text-(--err)" :title="t('scripts.parameters.remove')" data-test="remove-parameter" @click="form.parameters.splice(i, 1)">
              <RmmIcon name="delete" :size="16" />
            </button>
          </div>
          <span v-if="p.name.trim() && rowProblem(i)" class="text-small text-(--err)" data-test="parameter-problem">{{ rowProblem(i) }}</span>
          <div class="flex gap-2">
            <input v-model="p.description" class="rmm-input flex-1 min-w-0" :readonly="!canManage" :placeholder="t('scripts.parameters.description')" :aria-label="t('scripts.parameters.description')" maxlength="500" data-test="parameter-description">
            <input v-model="p.default" class="rmm-input flex-1 min-w-0" :readonly="!canManage || p.secret" :disabled="p.secret" :placeholder="p.secret ? t('scripts.parameters.noSecretDefault') : t('scripts.parameters.default')" :aria-label="t('scripts.parameters.default')" data-test="parameter-default">
          </div>
        </div>
      </div>
      <FormError :message="formError" />
    </RmmModal>

    <RmmModal
      v-model:open="deleteOpen"
      icon="delete"
      danger
      width="460px"
      :title="t('scripts.deleteTitle')"
      :description="toDelete ? t('scripts.deleteText', { name: toDelete.name }) : ''"
      :primary-label="t('scripts.delete')"
      @primary="confirmDelete"
    >
      <FormError :message="deleteError" />
    </RmmModal>
  </div>
</template>
