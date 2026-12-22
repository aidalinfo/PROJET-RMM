<script setup lang="ts">
// Nouveau paquet, en assistant : 1. le paquet (nom, description), 2. le type d'installation (MSI, EXE
// silencieux, winget, .deb, .rpm), 3. les paramètres de la première version, 4. le fichier (MSI, EXE,
// .deb, .rpm seulement). Paquet et version sont créés en quittant l'étape 3 ; la version n'est
// installable qu'une fois le fichier reçu et haché par le serveur. Avant la création, chaque étape
// franchie se rouvre d'un clic ; après, une erreur se corrige depuis la page du paquet.
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { emptyVersionDraft, needsFile, versionBody, versionProblems, type VersionDraft } from '~/utils/packages'

const { t } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.packages', 'packages.new'])
useHead({ title: () => t('packages.new') })

const name = ref('')
const description = ref('')
const draft = ref<VersionDraft>(emptyVersionDraft('msi'))
const showProblems = ref(false)
const pending = ref(false)
const errorText = ref<string | null>(null)
const createdPackage = ref<Schemas['PackageDto'] | null>(null)
const createdVersion = ref<Schemas['PackageVersionDto'] | null>(null)

const STEP = { package: 0, kind: 1, settings: 2, file: 3 } as const
const step = ref<number>(STEP.package)
const steps = computed(() => {
  const labels = [t('packages.wizard.steps.package'), t('packages.wizard.steps.kind'), t('packages.wizard.steps.settings')]
  return needsFile(draft.value.kind) ? [...labels, t('packages.wizard.steps.file')] : labels
})
const furthest = ref<number>(STEP.package)
/** Étapes rouvrables d'un clic : toutes celles franchies tant que rien n'est créé, aucune ensuite
 *  (rouvrir les paramètres créerait une seconde version). */
const reachable = computed(() => (createdVersion.value ? -1 : Math.min(furthest.value, STEP.settings)))

const stepValid = computed(() => {
  if (step.value === STEP.package) return name.value.trim().length > 0
  if (step.value === STEP.settings) return versionProblems(draft.value).length === 0
  return true
})

function goTo(index: number) {
  if (index > reachable.value) return
  showProblems.value = false
  errorText.value = null
  step.value = index
}

async function next() {
  showProblems.value = true
  if (!stepValid.value || pending.value) return
  if (step.value === STEP.settings) {
    await create()
    return
  }
  showProblems.value = false
  step.value += 1
  furthest.value = Math.max(furthest.value, step.value)
}

async function create() {
  pending.value = true
  errorText.value = null
  try {
    if (!createdPackage.value) {
      const { data, error } = await api.POST('/packages', { body: { name: name.value.trim(), description: description.value.trim() } })
      if (error || !data) {
        errorText.value = t(apiErrorKey(error))
        return
      }
      createdPackage.value = data
    }
    const pkg = createdPackage.value
    const { data, error } = await api.POST('/packages/{id}/versions', { params: { path: { id: pkg.id } }, body: versionBody(draft.value) })
    if (error || !data) {
      errorText.value = t(apiErrorKey(error))
      return
    }
    createdVersion.value = data
    toast.add({ title: t('packages.created', { name: pkg.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    if (needsFile(data.kind)) step.value = STEP.file
    else await navigateTo(`/packages/${pkg.id}`)
  } catch (e) {
    errorText.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6 w-full max-w-form mx-auto">
    <BackButton to="/packages" />
    <div class="flex flex-col items-center gap-2 text-center">
      <span class="size-11 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="deployed-code" :size="24" /></span>
      <h1 class="rmm-h1">{{ $t('packages.new') }}</h1>
      <p class="m-0 text-(--text-2)">{{ $t('packages.newSubtitle') }}</p>
    </div>

    <div v-if="meStatus === 'success' && !can('manage_packages')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('packages.forbidden') }}</div>

    <template v-else>
      <RmmStepper :steps="steps" :current="step" :reachable="reachable" @select="goTo" />

      <div v-if="step === STEP.file && createdVersion && createdPackage" class="rmm-card p-6 flex flex-col gap-4" data-test="upload-step">
        <div class="flex flex-col gap-1">
          <h2 class="rmm-h2">{{ $t('packages.uploadStep.title', { name: createdPackage.name, version: createdVersion.version }) }}</h2>
          <p class="m-0 text-ui text-(--text-2)">{{ $t('packages.uploadStep.description') }}</p>
        </div>
        <PackageFileUpload :version-id="createdVersion.id" :kind="createdVersion.kind" @uploaded="createdVersion = $event" />
        <PackageArgsWarning :kind="createdVersion.kind" :args="createdVersion.install_args.join('\n')" :file-name="createdVersion.file_name" />
        <div class="flex justify-end">
          <NuxtLink :to="`/packages/${createdPackage.id}`" class="rmm-btn no-underline hover:no-underline" data-test="to-package">{{ $t('packages.uploadStep.open') }}</NuxtLink>
        </div>
      </div>

      <form v-else class="rmm-card p-6 flex flex-col gap-[18px]" :data-wizard-step="step" @submit.prevent="next">
        <div class="flex flex-col gap-1">
          <h2 class="rmm-h2">{{ steps[step] }}</h2>
          <p class="m-0 text-ui text-(--text-2)">{{ $t(`packages.wizard.help.${['package', 'kind', 'settings'][step]}`) }}</p>
        </div>

        <template v-if="step === STEP.package">
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('packages.fields.name') }}</span>
            <input v-model="name" class="rmm-input" autocomplete="off" :placeholder="$t('packages.fields.namePlaceholder')" :disabled="!!createdPackage" data-test="name">
            <span v-if="showProblems && !name.trim()" class="text-small text-(--err)">{{ $t('packages.fields.nameRequired') }}</span>
          </label>
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('packages.fields.description') }}</span>
            <input v-model="description" class="rmm-input" autocomplete="off" :disabled="!!createdPackage" data-test="description">
          </label>
        </template>
        <PackageVersionForm v-else-if="step === STEP.kind" v-model="draft" part="kind" />
        <PackageVersionForm v-else v-model="draft" part="fields" :show-problems="showProblems" />

        <FormError :message="errorText" />
        <div class="flex items-center gap-2 pt-1">
          <NuxtLink v-if="step === STEP.package" to="/packages" class="rmm-btn no-underline hover:no-underline">{{ $t('common.cancel') }}</NuxtLink>
          <button v-else type="button" class="rmm-btn" data-test="previous" @click="goTo(step - 1)"><RmmIcon name="arrow-back" :size="18" />{{ $t('packages.wizard.previous') }}</button>
          <span class="flex-1" />
          <button v-if="step < STEP.settings" type="submit" class="rmm-btn rmm-btn--primary" data-test="next">{{ $t('packages.wizard.next') }}<RmmIcon name="arrow-forward" :size="18" /></button>
          <button v-else type="submit" class="rmm-btn rmm-btn--primary" :disabled="pending" data-test="create">{{ $t('packages.create') }}</button>
        </div>
      </form>
    </template>
  </div>
</template>
