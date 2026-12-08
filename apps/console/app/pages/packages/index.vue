<script setup lang="ts">
// Dépôt de paquets (lot 5, écart E18 : écran absent de la maquette, conçu dans son langage visuel).
// Liste des paquets de l'organisation ; les paquets retirés restent consultables (critère 6 :
// l'historique des déploiements les cite encore).
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { formatDate } from '~/utils/parc-format'

const PAGE = 50

const { t, locale } = useI18n()
const api = useRmmClient()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.packages'])
useHead({ title: () => t('packages.title') })

const items = ref<Schemas['PackageDto'][]>([])
const offset = ref(0)
const nextOffset = ref<number | null>(null)
const showRetired = ref(false)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load(from = 0) {
  state.value = 'pending'
  try {
    const { data, error } = await api.GET('/packages', { params: { query: { limit: PAGE, offset: from, include_retired: showRetired.value || undefined } } })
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
watch(showRetired, () => load(0))
onMounted(() => load(0))

const cols = 'grid-cols-[minmax(200px,1.2fr)_minmax(200px,2fr)_140px_120px_24px]'
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex items-end justify-between gap-6 flex-wrap">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('packages.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('packages.subtitle') }}</p>
      </div>
      <NuxtLink v-if="can('manage_packages')" to="/packages/new" class="rmm-btn rmm-btn--primary no-underline hover:no-underline" data-test="new-package">
        <RmmIcon name="add" :size="18" />{{ $t('packages.new') }}
      </NuxtLink>
    </div>
    <PackagesTabs active="packages" />

    <label class="self-start flex items-center gap-2 text-ui text-(--text-2) cursor-pointer">
      <input v-model="showRetired" type="checkbox" class="size-4 accent-(--accent)" data-test="show-retired">
      {{ $t('packages.showRetired') }}
    </label>

    <div v-if="meStatus === 'success' && !can('view_machines')" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('parc.forbidden') }}</div>
    <div v-else class="rmm-card overflow-x-auto">
      <div class="min-w-[760px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
          <span>{{ $t('packages.columns.name') }}</span><span>{{ $t('packages.columns.description') }}</span><span>{{ $t('packages.columns.created') }}</span><span>{{ $t('packages.columns.state') }}</span><span />
        </div>
        <div v-if="state === 'error'" class="px-5 py-16 text-center text-(--text-2)" data-test="load-error">
          {{ $t('packages.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
          <button type="button" class="rmm-btn ml-3" @click="load(offset)">{{ $t('common.retry') }}</button>
        </div>
        <div v-else-if="state === 'pending' && !items.length" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
        <div v-else-if="!items.length" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('packages.empty') }}</div>
        <NuxtLink
          v-for="p in items"
          :key="p.id"
          :to="`/packages/${p.id}`"
          class="rmm-list__row grid gap-4 items-center px-5 py-3.5 border-b border-(--border) text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
          :class="[cols, p.retired_at ? 'opacity-70' : '']"
          data-test="package-row"
        >
          <span class="flex items-center gap-2.5 min-w-0">
            <span class="size-8 shrink-0 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="deployed-code" :size="18" /></span>
            <span class="rmm-list__title font-medium truncate">{{ p.name }}</span>
          </span>
          <span class="text-ui text-(--text-2) truncate" :data-label="$t('packages.columns.description')">{{ p.description }}</span>
          <span class="text-ui text-(--text-2)" :data-label="$t('packages.columns.created')">{{ formatDate(p.created_at, locale) }}</span>
          <span :data-label="$t('packages.columns.state')">
            <span v-if="p.retired_at" class="rmm-pill bg-(--surface-2) text-(--text-2)" data-test="retired">{{ $t('packages.retired') }}</span>
            <span v-else class="rmm-pill bg-(--ok-soft) text-(--ok)">{{ $t('packages.available') }}</span>
          </span>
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
