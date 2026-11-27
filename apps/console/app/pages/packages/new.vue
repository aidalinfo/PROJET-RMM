<script setup lang="ts">
// Nouveau paquet : nom, description et première version (MSI, EXE silencieux avec ses arguments, ou
// winget par identifiant exact). Pour un MSI ou un EXE, le fichier se dépose ensuite, sur la même page :
// la version n'est installable qu'une fois le fichier reçu et haché par le serveur.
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

const valid = computed(() => name.value.trim().length > 0 && versionProblems(draft.value).length === 0)

async function submit() {
  showProblems.value = true
  if (!valid.value || pending.value) return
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
    if (!needsFile(data.kind)) await navigateTo(`/packages/${pkg.id}`)
  } catch (e) {
    errorText.value = t(apiErrorKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-6 max-w-[820px]">
    <BackButton to="/packages" />
    <div class="flex items-start gap-3.5">
      <span class="size-10 shrink-0 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent)"><RmmIcon name="deployed-code" :size="22" /></span>
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('packages.new') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('packages.newSubtitle') }}</p>
      </div>
    </div>

    <div v-if="meStatus === 'success' && !can('manage_packages')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('packages.forbidden') }}</div>

    <div v-else-if="createdVersion && createdPackage && needsFile(createdVersion.kind)" class="rmm-card p-6 flex flex-col gap-4" data-test="upload-step">
      <div class="flex flex-col gap-1">
        <h2 class="rmm-h2">{{ $t('packages.uploadStep.title', { name: createdPackage.name, version: createdVersion.version }) }}</h2>
        <p class="m-0 text-[13px] text-(--text-2)">{{ $t('packages.uploadStep.description') }}</p>
      </div>
      <PackageFileUpload :version-id="createdVersion.id" :kind="createdVersion.kind" @uploaded="createdVersion = $event" />
      <div class="flex justify-end">
        <NuxtLink :to="`/packages/${createdPackage.id}`" class="rmm-btn no-underline hover:no-underline" data-test="to-package">{{ $t('packages.uploadStep.open') }}</NuxtLink>
      </div>
    </div>

    <form v-else class="rmm-card p-6 flex flex-col gap-[18px]" @submit.prevent="submit">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('packages.fields.name') }}</span>
        <input v-model="name" class="rmm-input" autocomplete="off" :placeholder="$t('packages.fields.namePlaceholder')" :disabled="!!createdPackage" data-test="name">
        <span v-if="showProblems && !name.trim()" class="text-xs text-(--err)">{{ $t('packages.fields.nameRequired') }}</span>
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('packages.fields.description') }}</span>
        <input v-model="description" class="rmm-input" autocomplete="off" :disabled="!!createdPackage" data-test="description">
      </label>
      <div class="border-t border-(--border)" />
      <PackageVersionForm v-model="draft" :show-problems="showProblems" />
      <FormError :message="errorText" />
      <div class="flex justify-end gap-2">
        <NuxtLink to="/packages" class="rmm-btn no-underline hover:no-underline">{{ $t('common.cancel') }}</NuxtLink>
        <button type="submit" class="rmm-btn rmm-btn--primary" :disabled="pending" data-test="create">{{ $t('packages.create') }}</button>
      </div>
    </form>
  </div>
</template>
