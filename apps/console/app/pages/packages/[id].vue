<script setup lang="ts">
// Détail d'un paquet : versions (fichier, taille, empreinte SHA-256 calculée par le serveur, ou
// identifiant winget), dépôt du fichier d'une version MSI ou EXE, ajout, correction et retrait de
// versions, modification et retrait du paquet. Corriger une version (arguments, codes, délai, libellé)
// garde son type et son fichier ; le serveur refuse (409) tant qu'un déploiement actif s'en sert. Retirer est une suppression logique (lot 5 critère 6) : l'historique des déploiements garde
// nom, version et empreinte ; le serveur refuse (409) tant qu'un déploiement actif s'en sert.
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { formatBytes, formatDateTime } from '~/utils/parc-format'
import { deploymentLink, draftFromVersion, emptyVersionDraft, inUseErrorKey, needsFile, versionBody, versionProblems, versionUpdateBody, type VersionDraft } from '~/utils/packages'

const { t, locale } = useI18n()
const api = useRmmClient()
const route = useRoute()
const toast = useToast()
const { can } = useRmmMe()

const id = computed(() => String(route.params.id ?? ''))
const pkg = ref<Schemas['PackageDto'] | null>(null)
const versions = ref<Schemas['PackageVersionDto'][]>([])
const state = ref<'pending' | 'success' | 'notFound' | 'error'>('pending')
const errorText = ref<string | null>(null)

useBreadcrumbs(['nav.packages', 'packages.detail.title'])
useHead({ title: () => pkg.value?.name ?? t('packages.detail.title') })

async function load() {
  try {
    const { data, error, response } = await api.GET('/packages/{id}', { params: { path: { id: id.value } } })
    if (error || !data) {
      state.value = response?.status === 404 || response?.status === 400 ? 'notFound' : 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    pkg.value = data.package
    versions.value = [...data.versions].sort((a, b) => b.created_at.localeCompare(a.created_at))
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
watch(id, load, { immediate: true })

const manage = computed(() => can('manage_packages') && !pkg.value?.retired_at)

// Ajout d'une version.
const addOpen = ref(false)
const draft = ref<VersionDraft>(emptyVersionDraft('msi'))
const addProblems = ref(false)
const addPending = ref(false)
const addError = ref<string | null>(null)
function openAdd() {
  const last = versions.value.find((v) => !v.retired_at)
  draft.value = emptyVersionDraft(last?.kind ?? 'msi')
  if (last?.kind === 'winget') draft.value.wingetId = last.winget_id ?? ''
  addProblems.value = false
  addError.value = null
  addOpen.value = true
}
async function addVersion() {
  addProblems.value = true
  if (versionProblems(draft.value).length || addPending.value || !pkg.value) return
  addPending.value = true
  addError.value = null
  try {
    const { data, error } = await api.POST('/packages/{id}/versions', { params: { path: { id: pkg.value.id } }, body: versionBody(draft.value) })
    if (error || !data) {
      addError.value = t(apiErrorKey(error))
      return
    }
    addOpen.value = false
    toast.add({ title: t('packages.detail.versionAdded', { version: data.version }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await load()
  } catch (e) {
    addError.value = t(apiErrorKey(e))
  } finally {
    addPending.value = false
  }
}

// Correction d'une version.
const editTarget = ref<Schemas['PackageVersionDto'] | null>(null)
const editOpen = computed({ get: () => editTarget.value !== null, set: (v) => { if (!v) editTarget.value = null } })
const editDraft = ref<VersionDraft>(emptyVersionDraft('msi'))
const editProblems = ref(false)
const editPending = ref(false)
const editError = ref<string | null>(null)
function openEdit(version: Schemas['PackageVersionDto']) {
  editDraft.value = draftFromVersion(version)
  editProblems.value = false
  editError.value = null
  editTarget.value = version
}
async function saveVersion() {
  const target = editTarget.value
  editProblems.value = true
  if (!target || versionProblems(editDraft.value).length || editPending.value) return
  editPending.value = true
  editError.value = null
  try {
    const { data, error } = await api.PUT('/package-versions/{id}', { params: { path: { id: target.id } }, body: versionUpdateBody(editDraft.value) })
    if (error || !data) {
      editError.value = t(inUseErrorKey(error, 'packages.edit.inUseVersion'))
      return
    }
    versions.value = versions.value.map((v) => (v.id === data.id ? data : v))
    editTarget.value = null
    toast.add({ title: t('packages.edit.versionSaved', { version: data.version }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch (e) {
    editError.value = t(apiErrorKey(e))
  } finally {
    editPending.value = false
  }
}

// Modification du paquet (nom, description).
const packageEditOpen = ref(false)
const packageName = ref('')
const packageDescription = ref('')
const packageProblems = ref(false)
const packagePending = ref(false)
const packageError = ref<string | null>(null)
function openPackageEdit() {
  packageName.value = pkg.value?.name ?? ''
  packageDescription.value = pkg.value?.description ?? ''
  packageProblems.value = false
  packageError.value = null
  packageEditOpen.value = true
}
async function savePackage() {
  packageProblems.value = true
  if (!pkg.value || !packageName.value.trim() || packagePending.value) return
  packagePending.value = true
  packageError.value = null
  try {
    const { data, error } = await api.PATCH('/packages/{id}', { params: { path: { id: pkg.value.id } }, body: { name: packageName.value.trim(), description: packageDescription.value.trim() } })
    if (error || !data) {
      packageError.value = t(apiErrorKey(error))
      return
    }
    pkg.value = data
    packageEditOpen.value = false
    toast.add({ title: t('packages.edit.packageSaved', { name: data.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch (e) {
    packageError.value = t(apiErrorKey(e))
  } finally {
    packagePending.value = false
  }
}

function onUploaded(version: Schemas['PackageVersionDto']) {
  versions.value = versions.value.map((v) => (v.id === version.id ? version : v))
}

// Retraits.
const retireTarget = ref<{ kind: 'package' } | { kind: 'version'; version: Schemas['PackageVersionDto'] } | null>(null)
const retireOpen = computed({ get: () => retireTarget.value !== null, set: (v) => { if (!v) retireTarget.value = null } })
const retirePending = ref(false)
const retireError = ref<string | null>(null)
function askRetire(target: NonNullable<typeof retireTarget.value>) {
  retireError.value = null
  retireTarget.value = target
}
async function retire() {
  const target = retireTarget.value
  if (!target || !pkg.value || retirePending.value) return
  retirePending.value = true
  retireError.value = null
  try {
    const { error } = target.kind === 'package'
      ? await api.DELETE('/packages/{id}', { params: { path: { id: pkg.value.id } } })
      : await api.DELETE('/package-versions/{id}', { params: { path: { id: target.version.id } } })
    if (error) {
      retireError.value = t(inUseErrorKey(error, target.kind === 'package' ? 'packages.retire.inUsePackage' : 'packages.retire.inUseVersion'))
      return
    }
    toast.add({ title: target.kind === 'package' ? t('packages.retire.donePackage', { name: pkg.value.name }) : t('packages.retire.doneVersion', { version: target.version.version }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    retireTarget.value = null
    await load()
  } catch (e) {
    retireError.value = t(apiErrorKey(e))
  } finally {
    retirePending.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <BackButton to="/packages" />

    <div v-if="state === 'notFound'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="not-found">{{ $t('packages.detail.notFound') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('packages.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
    <div v-else-if="!pkg" class="rmm-card px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <div class="flex items-start gap-4 flex-wrap">
        <span class="size-12 shrink-0 grid place-items-center rounded-(--radius) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="deployed-code" :size="26" /></span>
        <div class="flex-1 min-w-[240px] flex flex-col gap-1.5">
          <h1 class="rmm-h1" data-test="package-name">{{ pkg.name }}</h1>
          <p v-if="pkg.description" class="m-0 text-(--text-2)">{{ pkg.description }}</p>
          <span class="text-small text-(--text-3)">{{ $t('packages.detail.createdAt', { date: formatDateTime(pkg.created_at, locale) }) }}</span>
        </div>
        <div v-if="manage" class="flex gap-2.5 flex-wrap">
          <button type="button" class="rmm-btn" data-test="edit-package" @click="openPackageEdit"><RmmIcon name="edit" :size="18" />{{ $t('packages.edit.package') }}</button>
          <button type="button" class="rmm-btn" data-test="add-version" @click="openAdd"><RmmIcon name="add" :size="18" />{{ $t('packages.detail.addVersion') }}</button>
          <button type="button" class="rmm-btn rmm-btn--danger" data-test="retire-package" @click="askRetire({ kind: 'package' })"><RmmIcon name="delete" :size="18" />{{ $t('packages.retire.package') }}</button>
        </div>
      </div>

      <div v-if="pkg.retired_at" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="retired-banner">
        <RmmIcon name="info" :size="18" class="text-(--warn)" />
        <span>{{ $t('packages.detail.retiredBanner', { date: formatDateTime(pkg.retired_at, locale) }) }}</span>
      </div>

      <section class="flex flex-col gap-3">
        <h2 class="rmm-h2">{{ $t('packages.detail.versions') }}</h2>
        <div v-if="!versions.length" class="rmm-card px-5 py-10 text-center text-(--text-2)">{{ $t('packages.detail.noVersion') }}</div>
        <div v-for="v in versions" :key="v.id" class="rmm-card p-5 flex flex-col gap-3" :class="v.retired_at ? 'opacity-70' : ''" :data-version="v.id">
          <div class="flex items-center gap-3 flex-wrap">
            <span class="font-mono font-semibold text-lead">{{ v.version }}</span>
            <span class="rmm-pill bg-(--surface-2) text-(--text)">{{ $t(`packages.kinds.${v.kind}`) }}</span>
            <span v-if="v.retired_at" class="rmm-pill bg-(--surface-2) text-(--text-2)">{{ $t('packages.retired') }}</span>
            <span v-else-if="v.ready" class="rmm-pill bg-(--ok-soft) text-(--ok)" data-test="ready">{{ $t('packages.detail.ready') }}</span>
            <span v-else class="rmm-pill bg-(--warn-soft) text-(--warn)" data-test="awaiting-file">{{ $t('packages.detail.awaitingFile') }}</span>
            <span class="text-small text-(--text-3)">{{ formatDateTime(v.created_at, locale) }}</span>
            <div class="flex-1" />
            <NuxtLink v-if="v.ready && can('manage_packages')" :to="deploymentLink([], { versionId: v.id })" class="rmm-btn rmm-btn--primary h-8! no-underline hover:no-underline" data-test="deploy-version">
              <RmmIcon name="play-arrow" :size="18" />{{ $t('packages.detail.deploy') }}
            </NuxtLink>
            <button v-if="manage && !v.retired_at" type="button" class="rmm-btn h-8!" data-test="edit-version" @click="openEdit(v)"><RmmIcon name="edit" :size="16" />{{ $t('packages.edit.version') }}</button>
            <button v-if="manage && !v.retired_at" type="button" class="rmm-btn h-8!" data-test="retire-version" @click="askRetire({ kind: 'version', version: v })">{{ $t('packages.retire.version') }}</button>
          </div>
          <dl class="grid grid-cols-[160px_1fr] gap-x-4 gap-y-1.5 m-0 text-ui">
            <template v-if="v.kind === 'winget'">
              <dt class="text-(--text-2)">{{ $t('packages.version.wingetId') }}</dt><dd class="m-0 font-mono">{{ v.winget_id }}</dd>
              <dt class="text-(--text-2)">{{ $t('packages.version.wingetVersion') }}</dt><dd class="m-0 font-mono">{{ v.winget_version || $t('packages.detail.latest') }}</dd>
              <dt class="text-(--text-2)">{{ $t('packages.version.wingetSource') }}</dt><dd class="m-0 font-mono" data-test="winget-source">{{ v.winget_source || $t('packages.detail.defaultSource') }}</dd>
            </template>
            <template v-else>
              <dt class="text-(--text-2)">{{ $t('packages.detail.file') }}</dt><dd class="m-0 font-mono">{{ v.file_name || '—' }}</dd>
              <template v-if="v.size_bytes != null">
                <dt class="text-(--text-2)">{{ $t('packages.upload.size') }}</dt><dd class="m-0 font-mono" data-test="version-size">{{ formatBytes(v.size_bytes, locale) }}</dd>
              </template>
              <template v-if="v.sha256">
                <dt class="text-(--text-2)">{{ $t('packages.upload.sha256') }}</dt><dd class="m-0 font-mono text-small break-all self-center" data-test="version-sha">{{ v.sha256 }}</dd>
              </template>
              <dt class="text-(--text-2)">{{ $t('packages.detail.args') }}</dt><dd class="m-0 font-mono">{{ v.install_args.length ? v.install_args.join(' ') : '—' }}</dd>
            </template>
            <dt class="text-(--text-2)">{{ $t('packages.version.exitCodes') }}</dt><dd class="m-0 font-mono">{{ v.success_exit_codes.join(', ') }}</dd>
            <dt class="text-(--text-2)">{{ $t('packages.version.timeout') }}</dt><dd class="m-0 font-mono">{{ v.timeout_secs }}</dd>
          </dl>
          <PackageArgsWarning v-if="!v.retired_at" :kind="v.kind" :args="v.install_args.join('\n')" :file-name="v.file_name" />
          <div v-if="manage && !v.retired_at && needsFile(v.kind) && !v.sha256" class="border-t border-(--border) pt-3">
            <PackageFileUpload :version-id="v.id" :kind="v.kind" @uploaded="onUploaded" />
          </div>
        </div>
      </section>
    </template>

    <RmmModal
      v-model:open="addOpen"
      icon="add"
      width="580px"
      :title="$t('packages.detail.addVersion')"
      :description="$t('packages.detail.addVersionDescription')"
      :primary-label="$t('packages.detail.addVersionSubmit')"
      :primary-disabled="addPending"
      @primary="addVersion"
    >
      <PackageVersionForm v-model="draft" :show-problems="addProblems" />
      <FormError :message="addError" />
    </RmmModal>

    <RmmModal
      v-model:open="editOpen"
      icon="edit"
      width="580px"
      :title="$t('packages.edit.versionTitle', { version: editTarget?.version ?? '' })"
      :description="$t('packages.edit.versionDescription', { kind: editTarget ? $t(`packages.kinds.${editTarget.kind}`) : '' })"
      :primary-label="$t('common.save')"
      :primary-disabled="editPending"
      @primary="saveVersion"
    >
      <PackageVersionForm v-model="editDraft" part="fields" :file-name="editTarget?.file_name" :show-problems="editProblems" />
      <FormError :message="editError" />
    </RmmModal>

    <RmmModal
      v-model:open="packageEditOpen"
      icon="edit"
      width="520px"
      :title="$t('packages.edit.packageTitle')"
      :primary-label="$t('common.save')"
      :primary-disabled="packagePending"
      @primary="savePackage"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('packages.fields.name') }}</span>
        <input v-model="packageName" class="rmm-input" autocomplete="off" data-test="edit-package-name">
        <span v-if="packageProblems && !packageName.trim()" class="text-small text-(--err)">{{ $t('packages.fields.nameRequired') }}</span>
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('packages.fields.description') }}</span>
        <input v-model="packageDescription" class="rmm-input" autocomplete="off" data-test="edit-package-description">
      </label>
      <FormError :message="packageError" />
    </RmmModal>

    <RmmModal
      v-model:open="retireOpen"
      icon="delete"
      danger
      width="520px"
      :title="retireTarget?.kind === 'version' ? $t('packages.retire.versionTitle', { version: retireTarget.version.version }) : $t('packages.retire.packageTitle', { name: pkg?.name ?? '' })"
      :description="retireTarget?.kind === 'version' ? $t('packages.retire.versionDescription') : $t('packages.retire.packageDescription')"
      :primary-label="$t(retireTarget?.kind === 'version' ? 'packages.retire.version' : 'packages.retire.confirm')"
      :primary-disabled="retirePending"
      @primary="retire"
    >
      <div class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--surface-2) text-ui" data-test="history-kept">
        <RmmIcon name="history" :size="18" class="text-(--text-2)" />
        <span>{{ $t('packages.retire.historyKept') }}</span>
      </div>
      <FormError :message="retireError" />
    </RmmModal>
  </div>
</template>
