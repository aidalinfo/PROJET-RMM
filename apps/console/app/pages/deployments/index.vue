<script setup lang="ts">
// Déploiements de l'organisation (paquets et correctifs Windows), du plus récent au plus ancien, avec
// le décompte des machines par état. Chaque ligne ouvre le suivi par machine.
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { formatDateTime } from '~/utils/parc-format'
import { retryableCount, succeededCount } from '~/utils/packages'

const PAGE = 50

const { t, locale } = useI18n()
const api = useRmmClient()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.packages', 'packages.tabs.deployments'])
useHead({ title: () => t('deployments.title') })

const items = ref<Schemas['DeploymentDto'][]>([])
const offset = ref(0)
const nextOffset = ref<number | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load(from = 0) {
  state.value = 'pending'
  try {
    const { data, error } = await api.GET('/deployments', { params: { query: { limit: PAGE, offset: from } } })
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
onMounted(() => load(0))

const canCreate = computed(() => can('manage_packages') || can('install_patches'))
function what(d: Schemas['DeploymentDto']): string {
  if (d.kind === 'windows_updates') return d.update_ids.length ? t('deployments.updatesNamed', { n: d.update_ids.length }) : t('deployments.updatesAll')
  return d.package ? `${d.package.name} ${d.package.version}` : '—'
}

const cols = 'grid-cols-[minmax(200px,1.4fr)_minmax(180px,1.2fr)_130px_minmax(200px,1.2fr)_150px_24px]'
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex items-end justify-between gap-6 flex-wrap">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('deployments.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('deployments.subtitle') }}</p>
      </div>
      <NuxtLink v-if="canCreate" to="/deployments/new" class="rmm-btn rmm-btn--primary no-underline hover:no-underline" data-test="new-deployment">
        <RmmIcon name="play-arrow" :size="18" />{{ $t('deployments.new') }}
      </NuxtLink>
    </div>
    <PackagesTabs active="deployments" />

    <div v-if="meStatus === 'success' && !can('view_machines')" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('parc.forbidden') }}</div>
    <div v-else class="rmm-card overflow-x-auto">
      <div class="min-w-[980px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
          <span>{{ $t('deployments.columns.name') }}</span><span>{{ $t('deployments.columns.what') }}</span><span>{{ $t('deployments.columns.status') }}</span><span>{{ $t('deployments.columns.progress') }}</span><span>{{ $t('deployments.columns.start') }}</span><span />
        </div>
        <div v-if="state === 'error'" class="px-5 py-16 text-center text-(--text-2)" data-test="load-error">
          {{ $t('deployments.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
          <button type="button" class="rmm-btn ml-3" @click="load(offset)">{{ $t('common.retry') }}</button>
        </div>
        <div v-else-if="state === 'pending' && !items.length" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
        <div v-else-if="!items.length" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('deployments.empty') }}</div>
        <NuxtLink
          v-for="d in items"
          :key="d.id"
          :to="`/deployments/${d.id}`"
          class="rmm-list__row rmm-list__row--dense grid gap-4 items-center px-5 border-b border-(--border) text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
          :class="cols"
          data-test="deployment-row"
        >
          <span class="flex flex-col min-w-0">
            <span class="rmm-list__title font-medium truncate">{{ d.name }}</span>
            <span class="text-small text-(--text-3)">{{ $t(`deployments.kinds.${d.kind}`) }}</span>
          </span>
          <span class="text-ui font-mono truncate" :data-label="$t('deployments.columns.what')">{{ what(d) }}</span>
          <span :data-label="$t('deployments.columns.status')"><DeploymentStatusPill :status="d.status" /></span>
          <span class="flex flex-col gap-1" :data-label="$t('deployments.columns.progress')">
            <span class="h-1.5 rounded-full bg-(--surface-2) overflow-hidden flex">
              <span class="h-full bg-(--ok)" :style="{ width: `${d.counts.total ? (succeededCount(d.counts) / d.counts.total) * 100 : 0}%` }" />
              <span class="h-full bg-(--err)" :style="{ width: `${d.counts.total ? (retryableCount(d.counts) / d.counts.total) * 100 : 0}%` }" />
            </span>
            <span class="text-small text-(--text-2)">{{ $t('deployments.progressText', { done: succeededCount(d.counts), failed: retryableCount(d.counts), total: d.counts.total }) }}</span>
          </span>
          <span class="text-ui text-(--text-2)" :data-label="$t('deployments.columns.start')">{{ formatDateTime(d.start_at, locale) }}</span>
          <RmmIcon name="chevron-right" :size="18" class="rmm-list__desktop text-(--text-3)" />
        </NuxtLink>
      </div>
    </div>
    <div v-if="offset > 0 || nextOffset !== null" class="flex items-center justify-end gap-2">
      <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="offset === 0" :title="$t('parc.previous')" @click="load(Math.max(0, offset - PAGE))"><RmmIcon name="chevron-left" :size="18" /></button>
      <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="nextOffset === null" :title="$t('parc.next')" @click="nextOffset !== null && load(nextOffset)"><RmmIcon name="chevron-right" :size="18" /></button>
    </div>
  </div>
</template>
