<script setup lang="ts">
// Nouveau déploiement (lot 5) : une version de paquet ou des correctifs Windows, sur des machines (la
// sélection venue de la liste des appareils arrive par `?machines=<id>,<id>`) ou un groupe, avec
// fenêtre de maintenance, simultanéité plafonnée (critère 5), tentatives et date de départ.
// `?kind=updates` ouvre directement les correctifs, `?version=<id>` présélectionne une version.
// Cohérence du système (lot 9) : seules les machines qui savent installer le contenu sont proposées
// (Windows pour MSI, EXE, winget et correctifs ; Linux de la bonne famille pour `.deb` et `.rpm`) ; une
// machine incompatible déjà sélectionnée bloque l'envoi (le serveur la refuserait), celle d'un groupe
// sera marquée « non applicable » par le serveur.
// Largeur `max-w-read` (1 080 px) et non `max-w-form` : le formulaire contient le tableau des postes
// (MachinePicker), arbitrage du brandbook du 8 décembre 2026 (#122, #133).
import type { Schemas } from '@rmm/api-client'

import { type Machine, useMachines } from '~/composables/useMachines'
import { useMachineGroups } from '~/composables/useMachineGroups'
import { apiErrorKey } from '~/utils/api-errors'
import { parseIdList } from '~/utils/execution-route'
import { browserTimeZone, type DeployedContent, type DeploymentKind, inRange, isCompatible, LIMITS, localInputToIso, requiredOs, requirementOf } from '~/utils/packages'

const { t } = useI18n()
const api = useRmmClient()
const route = useRoute()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()
const { groups } = useMachineGroups()
const { machines: known, resolve } = useMachines()

useBreadcrumbs(['nav.packages', 'deployments.new'])
useHead({ title: () => t('deployments.new') })

const initialIds = parseIdList(route.query.machines)
const initialVersion = parseIdList(route.query.version)[0] ?? null

const allowedKinds = computed<DeploymentKind[]>(() => (['package', 'windows_updates'] as const).filter((k) => can(k === 'package' ? 'manage_packages' : 'install_patches')))
// Segments : valeur `string` (SegmentedControl), toujours l'un des types autorisés.
const kind = ref<string>(route.query.kind === 'updates' ? 'windows_updates' : 'package')
watch(allowedKinds, (list) => {
  if (list.length && !list.includes(kind.value as DeploymentKind)) kind.value = list[0] as DeploymentKind
}, { immediate: true })
const kindOptions = computed(() => allowedKinds.value.map((k) => ({ value: k, label: t(`deployments.kinds.${k}`), icon: k === 'package' ? 'deployed-code' : 'update' })))

// Paquet et version.
const packages = ref<Schemas['PackageDto'][]>([])
const packageId = ref('')
const versions = ref<Schemas['PackageVersionDto'][]>([])
const versionId = ref('')
const readyVersions = computed(() => versions.value.filter((v) => v.ready))
const selectedPackage = computed(() => packages.value.find((p) => p.id === packageId.value) ?? null)
const selectedVersion = computed(() => versions.value.find((v) => v.id === versionId.value) ?? null)

async function loadPackages() {
  try {
    const { data } = await api.GET('/packages', { params: { query: { limit: 200 } } })
    packages.value = data?.items ?? []
  } catch {
    // Dépôt injoignable : la liste reste vide, le formulaire ne peut pas être envoyé.
    packages.value = []
  }
}
async function loadVersions(id: string) {
  versions.value = []
  if (!id) return
  try {
    const { data } = await api.GET('/packages/{id}', { params: { path: { id } } })
    versions.value = (data?.versions ?? []).filter((v) => !v.retired_at).sort((a, b) => b.created_at.localeCompare(a.created_at))
  } catch {
    versions.value = []
  }
  if (!readyVersions.value.some((v) => v.id === versionId.value)) versionId.value = readyVersions.value[0]?.id ?? ''
}
watch(packageId, (id) => loadVersions(id))

// Cible.
const targetMode = ref<string>('machines')
const selected = ref<Machine[]>([])
const groupId = ref('')
const targetOptions = computed(() => [
  { value: 'machines', label: t('deployments.form.targetMachines'), icon: 'devices' },
  { value: 'group', label: t('deployments.form.targetGroup'), icon: 'folder' },
])
// Contenu déployé : type de la version choisie, `null` pour les correctifs ; `undefined` tant qu'aucune
// version n'est choisie (rien n'est encore filtré).
const content = computed<DeployedContent | undefined>(() => {
  if (kind.value === 'windows_updates') return null
  return selectedVersion.value?.kind
})
const requiredSystem = computed(() => (content.value === undefined ? undefined : requiredOs(content.value)))
const requirementText = computed(() => (content.value === undefined ? '' : t(`deployments.form.requirements.${requirementOf(content.value)}`)))
const acceptMachine = (m: Machine) => content.value === undefined || isCompatible(content.value, m)
const incompatible = computed(() => (targetMode.value === 'machines' ? selected.value.filter((m) => !acceptMachine(m)) : []))
function removeIncompatible() {
  const ids = new Set(incompatible.value.map((m) => m.id))
  selected.value = selected.value.filter((m) => !ids.has(m.id))
}

// Planification.
const windows = ref<Schemas['MaintenanceWindowDto'][]>([])
const windowId = ref('')
const selectedWindow = computed(() => windows.value.find((w) => w.id === windowId.value) ?? null)
const startMode = ref<string>('now')
const startLocal = ref('')
const startOptions = computed(() => [
  { value: 'now', label: t('deployments.form.startNow') },
  { value: 'later', label: t('deployments.form.startLater') },
])
const zone = browserTimeZone()
const concurrency = ref<number>(LIMITS.concurrency.default)
const attempts = ref<number>(LIMITS.attempts.default)

async function loadWindows() {
  try {
    const { data } = await api.GET('/maintenance-windows', { params: { query: { limit: 200 } } })
    windows.value = data?.items ?? []
  } catch {
    windows.value = []
  }
}

// Nom proposé tant que l'utilisateur ne l'a pas écrit lui-même.
const name = ref('')
const nameEdited = ref(false)
const suggestedName = computed(() => {
  if (kind.value === 'windows_updates') return t('deployments.form.suggestedUpdates')
  if (selectedPackage.value && selectedVersion.value) return `${selectedPackage.value.name} ${selectedVersion.value.version}`
  return ''
})
watch(suggestedName, (value) => {
  if (!nameEdited.value) name.value = value
}, { immediate: true })

onMounted(async () => {
  const tasks: Promise<unknown>[] = [loadPackages(), loadWindows()]
  if (initialIds.length) {
    tasks.push(resolve(initialIds).then(() => {
      selected.value = initialIds.map((id) => known.value[id]).filter((m): m is Machine => !!m)
    }))
  }
  if (initialVersion) {
    tasks.push((async () => {
      try {
        const { data } = await api.GET('/package-versions/{id}', { params: { path: { id: initialVersion } } })
        if (data) {
          versionId.value = data.id
          packageId.value = data.package_id
        }
      } catch {
        // Version introuvable : rien de présélectionné.
      }
    })())
  }
  await Promise.all(tasks)
})

const problems = computed(() => {
  const list: string[] = []
  if (!name.value.trim()) list.push('name')
  if (kind.value === 'package' && !selectedVersion.value?.ready) list.push('version')
  if (targetMode.value === 'machines' ? selected.value.length === 0 : !groupId.value) list.push('target')
  if (incompatible.value.length) list.push('compatibility')
  if (startMode.value === 'later' && !localInputToIso(startLocal.value)) list.push('start')
  if (!inRange(concurrency.value, LIMITS.concurrency.min, LIMITS.concurrency.max)) list.push('concurrency')
  if (!inRange(attempts.value, LIMITS.attempts.min, LIMITS.attempts.max)) list.push('attempts')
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
  const common = {
    name: name.value.trim(),
    machine_ids: targetMode.value === 'machines' ? selected.value.map((m) => m.id) : null,
    group_id: targetMode.value === 'group' ? groupId.value : null,
    maintenance_window_id: windowId.value || null,
    max_concurrency: concurrency.value,
    max_attempts: attempts.value,
    start_at: startMode.value === 'later' ? localInputToIso(startLocal.value) : null,
  }
  try {
    const res = kind.value === 'package'
      ? await api.POST('/deployments', { body: { ...common, package_version_id: versionId.value } })
      : await api.POST('/windows-update-deployments', { body: { ...common, update_ids: [] } })
    if (res.error || !res.data) {
      const code = (res.error as { code?: unknown } | undefined)?.code
      errorText.value = t(code === 'incompatible_targets' ? 'deployments.form.errors.incompatible' : apiErrorKey(res.error))
      return
    }
    toast.add({ title: t('deployments.form.created', { name: res.data.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await navigateTo(`/deployments/${res.data.id}`)
  } catch (e) {
    errorText.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6 max-w-read">
    <BackButton to="/deployments" />
    <div class="flex items-start gap-3.5">
      <span class="size-10 shrink-0 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="play-arrow" :size="22" /></span>
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('deployments.new') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('deployments.form.subtitle') }}</p>
      </div>
    </div>

    <div v-if="meStatus === 'success' && !allowedKinds.length" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('deployments.form.forbidden') }}</div>
    <form v-else class="rmm-card p-6 flex flex-col gap-[22px]" @submit.prevent="submit">
      <div v-if="kindOptions.length > 1" class="flex flex-col gap-2">
        <span class="rmm-label">{{ $t('deployments.form.kind') }}</span>
        <SegmentedControl v-model="kind" :options="kindOptions" class="self-start" data-test="kind" />
      </div>

      <template v-if="kind === 'package'">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('deployments.form.package') }}</span>
            <select v-model="packageId" class="rmm-input cursor-pointer" data-test="package">
              <option value="" disabled>{{ $t('deployments.form.choosePackage') }}</option>
              <option v-for="p in packages" :key="p.id" :value="p.id">{{ p.name }}</option>
            </select>
          </label>
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('deployments.form.version') }}</span>
            <select v-model="versionId" class="rmm-input cursor-pointer font-mono" :disabled="!packageId" data-test="version">
              <option value="" disabled>{{ $t('deployments.form.chooseVersion') }}</option>
              <option v-for="v in readyVersions" :key="v.id" :value="v.id">{{ v.version }} · {{ $t(`packages.kinds.${v.kind}`) }}</option>
            </select>
          </label>
        </div>
        <span v-if="packageId && versions.length && !readyVersions.length" class="text-small text-(--warn)">{{ $t('deployments.form.noReadyVersion') }}</span>
        <span v-if="showProblems && problems.includes('version')" class="text-small text-(--err)">{{ $t('deployments.form.problems.version') }}</span>
        <div v-if="selectedVersion?.sha256" class="text-small text-(--text-2) flex flex-col gap-0.5">
          {{ $t('packages.upload.sha256') }}<span class="font-mono break-all">{{ selectedVersion.sha256 }}</span>
        </div>
      </template>
      <div v-else class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--accent-soft) text-ui" role="note" data-test="updates-note">
        <RmmIcon name="info" :size="18" class="text-(--accent-strong)" />
        <span>{{ $t('deployments.form.updatesNote') }}</span>
      </div>

      <div class="flex flex-col gap-2">
        <span class="rmm-label">{{ $t('deployments.form.target') }}</span>
        <SegmentedControl v-model="targetMode" :options="targetOptions" class="self-start" />
        <span v-if="requirementText" class="text-small text-(--text-2)" data-test="requirement">{{ $t('deployments.form.onlyCompatible', { system: requirementText }) }}</span>
        <MachinePicker v-if="targetMode === 'machines'" v-model="selected" :os="requiredSystem" :accept="acceptMachine" />
        <select v-else v-model="groupId" class="rmm-input cursor-pointer" data-test="group">
          <option value="" disabled>{{ $t('deployments.form.chooseGroup') }}</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
        <span v-if="targetMode === 'group' && requirementText" class="text-small text-(--text-2)" data-test="group-note">{{ $t('deployments.form.groupNotApplicable') }}</span>
        <div v-if="incompatible.length" class="flex flex-wrap items-center gap-2 text-small text-(--warn)" data-test="incompatible">
          <span>{{ $t('deployments.form.incompatible', { n: incompatible.length, system: requirementText, names: incompatible.map((m) => m.hostname).join(', ') }) }}</span>
          <button type="button" class="rmm-btn h-7! text-small" data-test="remove-incompatible" @click="removeIncompatible">{{ $t('deployments.form.removeIncompatible') }}</button>
        </div>
        <span v-if="showProblems && problems.includes('target')" class="text-small text-(--err)">{{ $t('deployments.form.problems.target') }}</span>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('deployments.form.window') }}</span>
          <select v-model="windowId" class="rmm-input cursor-pointer" data-test="window">
            <option value="">{{ $t('deployments.form.noWindow') }}</option>
            <option v-for="w in windows" :key="w.id" :value="w.id">{{ w.name }} · {{ w.start_time }} · {{ w.timezone }}</option>
          </select>
          <span class="text-small text-(--text-2)">{{ selectedWindow ? $t('deployments.form.windowHelp', { zone: selectedWindow.timezone }) : $t('deployments.form.noWindowHelp') }}</span>
        </label>
        <div class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('deployments.form.start') }}</span>
          <SegmentedControl v-model="startMode" :options="startOptions" class="self-start" />
          <input v-if="startMode === 'later'" v-model="startLocal" type="datetime-local" class="rmm-input font-mono" data-test="start-at">
          <span v-if="startMode === 'later'" class="text-small text-(--text-2)">{{ $t('deployments.form.startZone', { zone }) }}</span>
          <span v-if="showProblems && problems.includes('start')" class="text-small text-(--err)">{{ $t('deployments.form.problems.start') }}</span>
        </div>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('deployments.form.concurrency') }}</span>
          <input v-model.number="concurrency" type="number" min="1" max="1000" class="rmm-input font-mono" data-test="concurrency">
          <span class="text-small text-(--text-2)">{{ $t('deployments.form.concurrencyHelp') }}</span>
          <span v-if="showProblems && problems.includes('concurrency')" class="text-small text-(--err)">{{ $t('deployments.form.problems.concurrency') }}</span>
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('deployments.form.attempts') }}</span>
          <input v-model.number="attempts" type="number" min="1" max="10" class="rmm-input font-mono" data-test="attempts">
          <span class="text-small text-(--text-2)">{{ $t('deployments.form.attemptsHelp') }}</span>
          <span v-if="showProblems && problems.includes('attempts')" class="text-small text-(--err)">{{ $t('deployments.form.problems.attempts') }}</span>
        </label>
      </div>

      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('deployments.form.name') }}</span>
        <input v-model="name" class="rmm-input" autocomplete="off" data-test="name" @input="nameEdited = true">
        <span v-if="showProblems && problems.includes('name')" class="text-small text-(--err)">{{ $t('deployments.form.problems.name') }}</span>
      </label>

      <FormError :message="errorText" />
      <div class="flex justify-end gap-2">
        <NuxtLink to="/deployments" class="rmm-btn no-underline hover:no-underline">{{ $t('common.cancel') }}</NuxtLink>
        <button type="submit" class="rmm-btn rmm-btn--primary" :disabled="pending" data-test="submit">
          <RmmIcon name="play-arrow" :size="18" />{{ $t('deployments.form.submit') }}
        </button>
      </div>
    </form>
  </div>
</template>
