<script setup lang="ts">
// Recherche par logiciel installé (lot 1, inventaire) : « quels postes ont telle version de tel
// logiciel ». `GET /software` compare le nom **exact** (sans distinction de casse) et, si elle est
// donnée, la version exacte. La recherche est portée par l'URL (`?name=…&version=…`).
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'

type Match = Schemas['SoftwareMatchDto']

const PAGE = 50
const { t } = useI18n()
const api = useRmmClient()
const route = useRoute()
const router = useRouter()

useBreadcrumbs(['nav.devices', 'software.title'])
useHead({ title: () => t('software.title') })

const name = ref(typeof route.query.name === 'string' ? route.query.name : '')
const version = ref(typeof route.query.version === 'string' ? route.query.version : '')
const offset = ref(0)
const results = ref<Match[]>([])
const nextOffset = ref<number | null>(null)
const state = ref<'idle' | 'pending' | 'success' | 'error'>('idle')
const errorText = ref<string | null>(null)

const query = computed(() => ({
  name: typeof route.query.name === 'string' ? route.query.name.trim() : '',
  version: typeof route.query.version === 'string' ? route.query.version.trim() : '',
}))

async function load() {
  if (!query.value.name) {
    state.value = 'idle'
    results.value = []
    return
  }
  state.value = 'pending'
  try {
    const { data, error } = await api.GET('/software', {
      params: { query: { name: query.value.name, version: query.value.version || undefined, limit: PAGE, offset: offset.value } },
    })
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    results.value = data.items
    nextOffset.value = data.next_offset ?? null
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}

watch(query, () => {
  offset.value = 0
  void load()
}, { immediate: true })
watch(offset, () => void load())

function submit() {
  const q: Record<string, string> = {}
  if (name.value.trim()) q.name = name.value.trim()
  if (version.value.trim()) q.version = version.value.trim()
  void router.replace({ path: route.path, query: q })
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex flex-col gap-1.5">
      <h1 class="rmm-h1">{{ $t('software.title') }}</h1>
      <p class="m-0 text-(--text-2)">{{ $t('software.subtitle') }}</p>
    </div>

    <form class="rmm-card p-5 flex items-end gap-4 flex-wrap" data-test="software-form" @submit.prevent="submit">
      <label class="flex flex-col gap-1.5 flex-[2_1_260px]">
        <span class="rmm-label">{{ $t('software.name') }}</span>
        <input v-model="name" class="rmm-input" maxlength="300" :placeholder="$t('software.namePlaceholder')" data-test="software-name">
        <span class="text-small text-(--text-3)">{{ $t('software.exactHint') }}</span>
      </label>
      <label class="flex flex-col gap-1.5 flex-[1_1_160px]">
        <span class="rmm-label">{{ $t('software.version') }}</span>
        <input v-model="version" class="rmm-input font-mono" maxlength="100" :placeholder="$t('software.versionPlaceholder')" data-test="software-version">
        <span class="text-small text-(--text-3)">{{ $t('software.versionHint') }}</span>
      </label>
      <button type="submit" class="rmm-btn rmm-btn--primary mb-[22px]" :disabled="!name.trim()" data-test="software-submit"><RmmIcon name="search" :size="18" />{{ $t('software.search') }}</button>
    </form>

    <div v-if="state === 'error'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="load-error">
      {{ $t('software.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <div v-else-if="state !== 'idle'" class="rmm-card overflow-x-auto">
      <div class="min-w-[640px] rmm-list">
        <div class="rmm-list__head grid grid-cols-[minmax(200px,1.5fr)_minmax(200px,2fr)_160px] gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)">
          <span>{{ $t('software.columns.device') }}</span><span>{{ $t('software.columns.software') }}</span><span>{{ $t('software.columns.version') }}</span>
        </div>
        <div v-if="state === 'pending' && results.length === 0" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
        <div v-for="r in results" :key="`${r.machine_id}-${r.name}-${r.version}`" class="rmm-list__row grid grid-cols-[minmax(200px,1.5fr)_minmax(200px,2fr)_160px] gap-4 items-center px-5 py-3.5 border-b border-(--border)" data-test="software-row">
          <NuxtLink :to="`/devices/${r.machine_id}/software`" class="font-semibold truncate">{{ r.hostname }}</NuxtLink>
          <span class="truncate" :data-label="$t('software.columns.software')">{{ r.name }}</span>
          <span class="font-mono text-ui text-(--text-2)" :data-label="$t('software.columns.version')">{{ r.version ?? $t('software.noVersion') }}</span>
        </div>
        <div v-if="state === 'success' && results.length === 0" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('software.empty') }}</div>
      </div>
    </div>

    <div v-if="offset > 0 || nextOffset !== null" class="flex justify-end gap-2">
      <button type="button" class="rmm-btn" :disabled="offset === 0" @click="offset = Math.max(0, offset - PAGE)"><RmmIcon name="chevron-left" :size="18" />{{ $t('parc.previous') }}</button>
      <button type="button" class="rmm-btn" :disabled="nextOffset === null" @click="offset = nextOffset ?? offset">{{ $t('parc.next') }}<RmmIcon name="chevron-right" :size="18" /></button>
    </div>
  </div>
</template>
