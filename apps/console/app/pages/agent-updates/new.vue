<script setup lang="ts">
// Nouvelle campagne de mise à jour de l'agent (mécanisme 7) : une version publiée, sur des machines ou
// un groupe, envoyée par lots ; arrêt automatique si la part de refus et de retours arrière dépasse le
// seuil ; délai accordé au nouvel agent pour se connecter avant le retour arrière ; échéance au-delà de
// laquelle les machines non terminées (hors ligne, par exemple) sont closes. Le serveur retient
// pour chaque machine le binaire de son système et de son architecture (sinon : « non pris en charge »)
// et saute celles déjà à la version cible.
// Largeur `max-w-read` (1 080 px) et non `max-w-form` : le formulaire contient le tableau des postes
// (MachinePicker), arbitrage du brandbook (#122, #133).
import type { Schemas } from '@rmm/api-client'

import { type Machine, useMachines } from '~/composables/useMachines'
import { useMachineGroups } from '~/composables/useMachineGroups'
import { CAMPAIGN_LIMITS, publishedVersions } from '~/utils/agent-updates'
import { apiErrorKey } from '~/utils/api-errors'
import { parseIdList } from '~/utils/execution-route'
import { inRange } from '~/utils/packages'

const { t } = useI18n()
const api = useRmmClient()
const route = useRoute()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()
const { groups } = useMachineGroups()
const { machines: known, resolve } = useMachines()

useBreadcrumbs(['nav.packages', 'agentUpdates.new'])
useHead({ title: () => t('agentUpdates.new') })

const initialIds = parseIdList(route.query.machines)

const releases = ref<Schemas['AgentReleaseDto'][]>([])
const versions = computed(() => publishedVersions(releases.value))
const version = ref('')
// Systèmes couverts par la version choisie : rappelés sous la liste.
const coverage = computed(() => releases.value.filter((r) => r.version === version.value && !r.retired_at).map((r) => `${t(`agentUpdates.os.${r.os_family}`)} ${r.arch}`))

const targetMode = ref<string>('machines')
const selected = ref<Machine[]>([])
const groupId = ref('')
const targetOptions = computed(() => [
  { value: 'machines', label: t('deployments.form.targetMachines'), icon: 'devices' },
  { value: 'group', label: t('deployments.form.targetGroup'), icon: 'folder' },
])

const batchSize = ref<number>(CAMPAIGN_LIMITS.batchSize.default)
const threshold = ref<number>(CAMPAIGN_LIMITS.threshold.default)
const rollbackAfter = ref<number>(CAMPAIGN_LIMITS.rollbackAfter.default)
const deadlineHours = ref<number>(CAMPAIGN_LIMITS.deadlineHours.default)

const name = ref('')
const nameEdited = ref(false)
const suggestedName = computed(() => (version.value ? t('agentUpdates.form.suggestedName', { version: version.value }) : ''))
watch(suggestedName, (value) => {
  if (!nameEdited.value) name.value = value
}, { immediate: true })

onMounted(async () => {
  const tasks: Promise<unknown>[] = [(async () => {
    try {
      const { data } = await api.GET('/agent-releases', { params: { query: { include_retired: false } } })
      releases.value = data?.items ?? []
    } catch {
      // Catalogue injoignable : la liste reste vide, le formulaire ne peut pas être envoyé.
      releases.value = []
    }
    if (!version.value) version.value = versions.value[0] ?? ''
  })()]
  if (initialIds.length) {
    tasks.push(resolve(initialIds).then(() => {
      selected.value = initialIds.map((id) => known.value[id]).filter((m): m is Machine => !!m)
    }))
  }
  await Promise.all(tasks)
})

const problems = computed(() => {
  const list: string[] = []
  if (!name.value.trim()) list.push('name')
  if (!version.value) list.push('version')
  if (targetMode.value === 'machines' ? selected.value.length === 0 : !groupId.value) list.push('target')
  if (!inRange(batchSize.value, CAMPAIGN_LIMITS.batchSize.min, CAMPAIGN_LIMITS.batchSize.max)) list.push('batch')
  if (!inRange(threshold.value, CAMPAIGN_LIMITS.threshold.min, CAMPAIGN_LIMITS.threshold.max)) list.push('threshold')
  if (!inRange(rollbackAfter.value, CAMPAIGN_LIMITS.rollbackAfter.min, CAMPAIGN_LIMITS.rollbackAfter.max)) list.push('rollback')
  if (!inRange(deadlineHours.value, CAMPAIGN_LIMITS.deadlineHours.min, CAMPAIGN_LIMITS.deadlineHours.max)) list.push('deadline')
  return list
})
const showProblems = ref(false)
const pending = ref(false)
const errorText = ref<string | null>(null)

async function submit() {
  showProblems.value = true
  if (problems.value.length || pending.value) return
  pending.value = true
  errorText.value = null
  try {
    const { data, error } = await api.POST('/agent-update-campaigns', {
      body: {
        name: name.value.trim(),
        version: version.value,
        machine_ids: targetMode.value === 'machines' ? selected.value.map((m) => m.id) : null,
        group_id: targetMode.value === 'group' ? groupId.value : null,
        batch_size: batchSize.value,
        failure_threshold_percent: threshold.value,
        rollback_after_secs: rollbackAfter.value,
        deadline_hours: deadlineHours.value,
      },
    })
    if (error || !data) {
      errorText.value = t(apiErrorKey(error))
      return
    }
    toast.add({ title: t('agentUpdates.form.created', { name: data.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await navigateTo(`/agent-updates/${data.id}`)
  } catch (e) {
    errorText.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6 max-w-read">
    <BackButton to="/agent-updates" />
    <div class="flex items-start gap-3.5">
      <span class="size-10 shrink-0 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="update" :size="22" /></span>
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('agentUpdates.new') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('agentUpdates.form.subtitle') }}</p>
      </div>
    </div>

    <div v-if="meStatus === 'success' && !can('manage_machines')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('agentUpdates.form.forbidden') }}</div>
    <form v-else class="rmm-card p-6 flex flex-col gap-[22px]" @submit.prevent="submit">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('agentUpdates.form.version') }}</span>
        <select v-model="version" class="rmm-input cursor-pointer font-mono" data-test="version">
          <option value="" disabled>{{ $t('agentUpdates.form.chooseVersion') }}</option>
          <option v-for="v in versions" :key="v" :value="v">{{ v }}</option>
        </select>
        <span v-if="!versions.length" class="text-small text-(--warn)" data-test="no-release">{{ $t('agentUpdates.form.noRelease') }}</span>
        <span v-else-if="coverage.length" class="text-small text-(--text-2)" data-test="coverage">{{ $t('agentUpdates.form.coverage', { systems: coverage.join(', ') }) }}</span>
        <span v-if="showProblems && problems.includes('version')" class="text-small text-(--err)">{{ $t('agentUpdates.form.problems.version') }}</span>
      </label>

      <div class="flex flex-col gap-2">
        <span class="rmm-label">{{ $t('deployments.form.target') }}</span>
        <SegmentedControl v-model="targetMode" :options="targetOptions" class="self-start" />
        <MachinePicker v-if="targetMode === 'machines'" v-model="selected" />
        <select v-else v-model="groupId" class="rmm-input cursor-pointer" data-test="group">
          <option value="" disabled>{{ $t('deployments.form.chooseGroup') }}</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
        <span class="text-small text-(--text-2)">{{ $t('agentUpdates.form.targetHelp') }}</span>
        <span v-if="showProblems && problems.includes('target')" class="text-small text-(--err)">{{ $t('deployments.form.problems.target') }}</span>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('agentUpdates.form.batchSize') }}</span>
          <input v-model.number="batchSize" type="number" min="1" max="1000" class="rmm-input font-mono" data-test="batch-size">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.form.batchSizeHelp') }}</span>
          <span v-if="showProblems && problems.includes('batch')" class="text-small text-(--err)">{{ $t('agentUpdates.form.problems.batch') }}</span>
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('agentUpdates.form.threshold') }}</span>
          <input v-model.number="threshold" type="number" min="0" max="100" class="rmm-input font-mono" data-test="threshold">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.form.thresholdHelp') }}</span>
          <span v-if="showProblems && problems.includes('threshold')" class="text-small text-(--err)">{{ $t('agentUpdates.form.problems.threshold') }}</span>
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('agentUpdates.form.rollbackAfter') }}</span>
          <input v-model.number="rollbackAfter" type="number" min="30" max="3600" class="rmm-input font-mono" data-test="rollback-after">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.form.rollbackAfterHelp') }}</span>
          <span v-if="showProblems && problems.includes('rollback')" class="text-small text-(--err)">{{ $t('agentUpdates.form.problems.rollback') }}</span>
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('agentUpdates.form.deadline') }}</span>
          <input v-model.number="deadlineHours" type="number" min="1" max="2160" class="rmm-input font-mono" data-test="deadline-hours">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.form.deadlineHelp') }}</span>
          <span v-if="showProblems && problems.includes('deadline')" class="text-small text-(--err)">{{ $t('agentUpdates.form.problems.deadline') }}</span>
        </label>
      </div>

      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('agentUpdates.form.name') }}</span>
        <input v-model="name" class="rmm-input" autocomplete="off" data-test="name" @input="nameEdited = true">
        <span v-if="showProblems && problems.includes('name')" class="text-small text-(--err)">{{ $t('agentUpdates.form.problems.name') }}</span>
      </label>

      <FormError :message="errorText" />
      <div class="flex justify-end gap-2">
        <NuxtLink to="/agent-updates" class="rmm-btn no-underline hover:no-underline">{{ $t('common.cancel') }}</NuxtLink>
        <button type="submit" class="rmm-btn rmm-btn--primary" :disabled="pending" data-test="submit">
          <RmmIcon name="update" :size="18" />{{ $t('agentUpdates.form.submit') }}
        </button>
      </div>
    </form>
  </div>
</template>
