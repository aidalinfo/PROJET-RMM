<script setup lang="ts">
// Mises à jour de l'agent (mécanisme 7, ADR 0007) : campagnes de l'organisation, de la plus récente à la
// plus ancienne, avec le décompte des machines par état ; puis les versions d'agent publiées (catalogue
// de l'instance). Publier et retirer une version est réservé à l'administrateur de l'instance (`GET /me`,
// `instance_admin`) : le serveur le revérifie. La maquette n'a pas d'écran pour cette rubrique : la page
// reprend la forme de la liste des déploiements.
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { type AgentRelease, isValidVersion, kindsFor, publishErrorKey, RELEASE_ARCH, RELEASE_OS, type ReleaseArch, type ReleaseKind, type ReleaseOs, shortSha } from '~/utils/agent-updates'
import { formatBytes, formatDateTime } from '~/utils/parc-format'

const PAGE = 50

const { t, locale } = useI18n()
const api = useRmmClient()
const toast = useToast()
const publisher = useReleasePublisher()
const { me, can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.packages', 'nav.agentUpdates'])
useHead({ title: () => t('agentUpdates.title') })

const isInstanceAdmin = computed(() => me.value?.instance_admin === true)

// Campagnes.
const items = ref<Schemas['CampaignDto'][]>([])
const offset = ref(0)
const nextOffset = ref<number | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load(from = 0) {
  state.value = 'pending'
  try {
    const { data, error } = await api.GET('/agent-update-campaigns', { params: { query: { limit: PAGE, offset: from } } })
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    items.value = data.items
    offset.value = from
    nextOffset.value = data.next_offset ?? null
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}

// Versions publiées (les retirées ne sont pas affichées).
const releases = ref<AgentRelease[]>([])
const releasesState = ref<'pending' | 'success' | 'error'>('pending')
async function loadReleases() {
  releasesState.value = 'pending'
  try {
    const { data, error } = await api.GET('/agent-releases', { params: { query: { include_retired: false } } })
    releases.value = error || !data ? [] : data.items.filter((r) => !r.retired_at)
    releasesState.value = error || !data ? 'error' : 'success'
  } catch {
    releases.value = []
    releasesState.value = 'error'
  }
}
onMounted(() => Promise.all([load(0), loadReleases()]))

const done = (c: Schemas['CampaignCountsDto']) => c.succeeded
const failed = (c: Schemas['CampaignCountsDto']) => c.rejected + c.rolled_back + c.failed

// Publication (administrateur de l'instance).
const publishOpen = ref(false)
const form = reactive({ version: '', os_family: 'windows' as ReleaseOs, arch: 'x86_64' as ReleaseArch, kind: 'binary' as ReleaseKind, notes: '' })
const file = ref<File | null>(null)
const progress = ref(0)
const publishing = ref(false)
const publishError = ref<string | null>(null)
const osOptions = computed(() => RELEASE_OS.map((os) => ({ value: os, label: t(`agentUpdates.os.${os}`) })))
const archOptions = computed(() => RELEASE_ARCH.map((arch) => ({ value: arch, label: t(`agentUpdates.arch.${arch}`) })))
// Paquets deb et rpm : Linux seulement (installeurs, jamais choisis par une campagne ; ADR 0015).
const kindOptions = computed(() => kindsFor(form.os_family).map((kind) => ({ value: kind, label: t(`agentUpdates.kind.${kind}`) })))
watch(() => form.os_family, (os) => {
  if (!kindsFor(os).includes(form.kind)) form.kind = 'binary'
})

function openPublish() {
  form.version = ''
  form.notes = ''
  file.value = null
  progress.value = 0
  publishError.value = null
  publishOpen.value = true
}
function pick(event: Event) {
  const input = event.target as HTMLInputElement
  file.value = input.files?.[0] ?? null
}
async function publish() {
  if (publishing.value) return
  publishError.value = null
  if (!isValidVersion(form.version.trim())) {
    publishError.value = t('agentUpdates.publish.errors.version')
    return
  }
  if (!file.value) {
    publishError.value = t('agentUpdates.publish.errors.file')
    return
  }
  if (!publisher) {
    publishError.value = t('agentUpdates.publish.errors.network')
    return
  }
  publishing.value = true
  try {
    const result = await publisher({ ...form, version: form.version.trim() }, file.value, (p) => {
      progress.value = p.total ? Math.round((p.loaded / p.total) * 100) : 0
    })
    if (!result.ok) {
      publishError.value = t(publishErrorKey(result))
      return
    }
    publishOpen.value = false
    toast.add({ title: t('agentUpdates.publish.done', { version: result.release.version }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await loadReleases()
  } finally {
    publishing.value = false
  }
}

// Retrait d'une version (administrateur de l'instance).
const retireTarget = ref<AgentRelease | null>(null)
const retireOpen = ref(false)
const retireError = ref<string | null>(null)
const retiring = ref(false)
function askRetire(release: AgentRelease) {
  retireTarget.value = release
  retireError.value = null
  retireOpen.value = true
}
async function retire() {
  const target = retireTarget.value
  if (!target || retiring.value) return
  retiring.value = true
  retireError.value = null
  try {
    const { error, response } = await api.DELETE('/agent-releases/{id}', { params: { path: { id: target.id } } })
    if (error || !response.ok) {
      retireError.value = t(apiErrorKey(error))
      return
    }
    retireOpen.value = false
    toast.add({ title: t('agentUpdates.retire.done', { version: target.version }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    // Le retrait clôt les machines qui attendaient cette version : les campagnes ont pu changer.
    await Promise.all([loadReleases(), load(0)])
  } catch (e) {
    retireError.value = t(apiErrorKey(e))
  } finally {
    retiring.value = false
  }
}

const cols = 'grid-cols-[minmax(200px,1.4fr)_140px_130px_minmax(200px,1.2fr)_150px_24px]'
const releaseCols = 'grid-cols-[minmax(120px,1fr)_110px_100px_100px_minmax(140px,1fr)_150px_110px]'
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex items-end justify-between gap-6 flex-wrap">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('agentUpdates.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('agentUpdates.subtitle') }}</p>
      </div>
      <NuxtLink v-if="can('manage_machines')" to="/agent-updates/new" class="rmm-btn rmm-btn--primary no-underline hover:no-underline" data-test="new-campaign">
        <RmmIcon name="update" :size="18" />{{ $t('agentUpdates.new') }}
      </NuxtLink>
    </div>
    <PackagesTabs active="agentUpdates" />

    <div v-if="meStatus === 'success' && !can('view_machines')" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('parc.forbidden') }}</div>
    <template v-else>
      <section class="flex flex-col gap-3">
        <h2 class="rmm-h2">{{ $t('agentUpdates.campaigns') }}</h2>
        <div class="rmm-card overflow-x-auto">
          <div class="min-w-[900px] rmm-list">
            <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
              <span>{{ $t('agentUpdates.columns.name') }}</span><span>{{ $t('agentUpdates.columns.version') }}</span><span>{{ $t('agentUpdates.columns.status') }}</span><span>{{ $t('agentUpdates.columns.progress') }}</span><span>{{ $t('agentUpdates.columns.created') }}</span><span />
            </div>
            <div v-if="state === 'error'" class="px-5 py-16 text-center text-(--text-2)" data-test="load-error">
              {{ $t('agentUpdates.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
              <button type="button" class="rmm-btn ml-3" @click="load(offset)">{{ $t('common.retry') }}</button>
            </div>
            <div v-else-if="state === 'pending' && !items.length" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
            <div v-else-if="!items.length" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('agentUpdates.empty') }}</div>
            <NuxtLink
              v-for="c in items"
              :key="c.id"
              :to="`/agent-updates/${c.id}`"
              class="rmm-list__row grid gap-4 items-center px-5 py-3.5 border-b border-(--border) text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
              :class="cols"
              data-test="campaign-row"
            >
              <span class="rmm-list__title font-medium truncate">{{ c.name }}</span>
              <span class="text-ui font-mono truncate" :data-label="$t('agentUpdates.columns.version')">{{ c.version }}</span>
              <span :data-label="$t('agentUpdates.columns.status')"><CampaignStatusPill :status="c.status" /></span>
              <span class="flex flex-col gap-1" :data-label="$t('agentUpdates.columns.progress')">
                <span class="h-1.5 rounded-full bg-(--surface-2) overflow-hidden flex">
                  <span class="h-full bg-(--ok)" :style="{ width: `${c.counts.total ? (done(c.counts) / c.counts.total) * 100 : 0}%` }" />
                  <span class="h-full bg-(--err)" :style="{ width: `${c.counts.total ? (failed(c.counts) / c.counts.total) * 100 : 0}%` }" />
                </span>
                <span class="text-small text-(--text-2)">{{ $t('agentUpdates.progressText', { done: done(c.counts), failed: failed(c.counts), total: c.counts.total }) }}</span>
              </span>
              <span class="text-ui text-(--text-2)" :data-label="$t('agentUpdates.columns.created')">{{ formatDateTime(c.created_at, locale) }}</span>
              <RmmIcon name="chevron-right" :size="18" class="rmm-list__desktop text-(--text-3)" />
            </NuxtLink>
          </div>
        </div>
        <div v-if="offset > 0 || nextOffset !== null" class="flex items-center justify-end gap-2">
          <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="offset === 0" :title="$t('parc.previous')" @click="load(Math.max(0, offset - PAGE))"><RmmIcon name="chevron-left" :size="18" /></button>
          <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="nextOffset === null" :title="$t('parc.next')" @click="nextOffset !== null && load(nextOffset)"><RmmIcon name="chevron-right" :size="18" /></button>
        </div>
      </section>

      <section class="flex flex-col gap-3">
        <div class="flex items-end justify-between gap-4 flex-wrap">
          <div class="flex flex-col gap-1">
            <h2 class="rmm-h2">{{ $t('agentUpdates.releases.title') }}</h2>
            <p class="m-0 text-ui text-(--text-2)">{{ $t('agentUpdates.releases.subtitle') }}</p>
          </div>
          <button v-if="isInstanceAdmin" type="button" class="rmm-btn" data-test="publish" @click="openPublish">
            <RmmIcon name="upload" :size="18" />{{ $t('agentUpdates.publish.action') }}
          </button>
        </div>
        <div class="rmm-card overflow-x-auto">
          <div class="min-w-[860px] rmm-list">
            <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="releaseCols">
              <span>{{ $t('agentUpdates.releases.version') }}</span><span>{{ $t('agentUpdates.releases.os') }}</span><span>{{ $t('agentUpdates.releases.arch') }}</span><span>{{ $t('agentUpdates.releases.size') }}</span><span>{{ $t('agentUpdates.releases.sha256') }}</span><span>{{ $t('agentUpdates.releases.published') }}</span><span />
            </div>
            <div v-if="releasesState === 'error'" class="px-5 py-10 text-center text-(--text-2)" data-test="releases-error">{{ $t('agentUpdates.releases.loadError') }}</div>
            <div v-else-if="releasesState === 'pending' && !releases.length" class="px-5 py-8 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
            <div v-else-if="!releases.length" class="px-5 py-10 text-center text-(--text-2)" data-test="releases-empty">{{ $t('agentUpdates.releases.empty') }}</div>
            <div v-for="r in releases" :key="r.id" class="rmm-list__row grid gap-4 items-center px-5 py-3 border-b border-(--border) text-ui" :class="releaseCols" data-test="release-row">
              <span class="font-mono font-medium truncate">{{ r.version }}</span>
              <span :data-label="$t('agentUpdates.releases.os')">{{ $t(`agentUpdates.os.${r.os_family}`) }}<span v-if="r.kind !== 'binary'" class="text-(--text-2)" data-test="release-kind"> · {{ $t(`agentUpdates.kind.${r.kind}`) }}</span></span>
              <span class="font-mono" :data-label="$t('agentUpdates.releases.arch')">{{ $t(`agentUpdates.arch.${r.arch}`) }}</span>
              <span :data-label="$t('agentUpdates.releases.size')">{{ formatBytes(r.size_bytes, locale) }}</span>
              <span class="font-mono text-(--text-2) truncate" :title="r.sha256" :data-label="$t('agentUpdates.releases.sha256')">{{ shortSha(r.sha256) }}</span>
              <span class="text-(--text-2)" :data-label="$t('agentUpdates.releases.published')">{{ formatDateTime(r.published_at, locale) }}</span>
              <span class="rmm-list__actions flex justify-end">
                <button v-if="isInstanceAdmin" type="button" class="rmm-btn h-8! text-small" data-test="retire" @click="askRetire(r)">{{ $t('agentUpdates.retire.action') }}</button>
              </span>
            </div>
          </div>
        </div>
      </section>
    </template>

    <RmmModal
      v-model:open="publishOpen"
      icon="upload"
      width="560px"
      :title="$t('agentUpdates.publish.title')"
      :description="$t('agentUpdates.publish.description')"
      :primary-label="$t('agentUpdates.publish.submit')"
      :primary-disabled="publishing"
      @primary="publish"
    >
      <div class="flex flex-col gap-4">
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('agentUpdates.publish.version') }}</span>
          <input v-model="form.version" class="rmm-input font-mono" autocomplete="off" data-test="publish-version">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.publish.versionHelp') }}</span>
        </label>
        <div class="grid grid-cols-3 gap-4">
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('agentUpdates.releases.os') }}</span>
            <select v-model="form.os_family" class="rmm-input cursor-pointer" data-test="publish-os">
              <option v-for="o in osOptions" :key="o.value" :value="o.value">{{ o.label }}</option>
            </select>
          </label>
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('agentUpdates.releases.arch') }}</span>
            <select v-model="form.arch" class="rmm-input cursor-pointer font-mono" data-test="publish-arch">
              <option v-for="o in archOptions" :key="o.value" :value="o.value">{{ o.label }}</option>
            </select>
          </label>
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('agentUpdates.releases.kind') }}</span>
            <select v-model="form.kind" class="rmm-input cursor-pointer" data-test="publish-kind">
              <option v-for="o in kindOptions" :key="o.value" :value="o.value">{{ o.label }}</option>
            </select>
          </label>
        </div>
        <span class="text-small text-(--text-2) -mt-2">{{ $t('agentUpdates.publish.kindHelp') }}</span>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('agentUpdates.publish.notes') }}</span>
          <textarea v-model="form.notes" rows="3" class="rmm-input py-2" data-test="publish-notes" />
        </label>
        <label class="rmm-btn self-start cursor-pointer">
          <RmmIcon name="folder" :size="18" />{{ file ? $t('agentUpdates.publish.change') : $t('agentUpdates.publish.choose') }}
          <input type="file" class="sr-only" :disabled="publishing" data-test="publish-file" @change="pick">
        </label>
        <span v-if="file" class="text-small text-(--text-2) font-mono">{{ file.name }} · {{ formatBytes(file.size, locale) }}</span>
        <span v-if="publishing" class="text-small text-(--text-2)">{{ $t('agentUpdates.publish.progress', { percent: progress }) }}</span>
        <FormError :message="publishError" />
      </div>
    </RmmModal>

    <RmmModal
      v-model:open="retireOpen"
      icon="delete"
      danger
      width="500px"
      :title="$t('agentUpdates.retire.title', { version: retireTarget?.version ?? '' })"
      :description="$t('agentUpdates.retire.description')"
      :primary-label="$t('agentUpdates.retire.action')"
      :primary-disabled="retiring"
      @primary="retire"
    >
      <FormError :message="retireError" />
    </RmmModal>
  </div>
</template>
