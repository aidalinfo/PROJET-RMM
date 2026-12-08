<script setup lang="ts">
// Onglet « Logiciels » du détail (inventaire, lot 1) : logiciels installés, avec recherche. L'API les
// sert par pages et sans filtre (`/machines/{id}/software`) : on charge toutes les pages (200 par
// requête), puis la recherche filtre localement sur le nom, l'éditeur et la version.
import type { Schemas } from '@rmm/api-client'

import { useDeviceContext } from '~/composables/useDeviceContext'
import { apiErrorKey } from '~/utils/api-errors'
import { formatDate } from '~/utils/parc-format'

type Software = Schemas['SoftwareDto']

const MAX_ITEMS = 10000
const { t, locale } = useI18n()
const api = useRmmClient()
const { machine } = useDeviceContext()

const items = ref<Software[]>([])
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)
const search = ref('')

async function load() {
  const m = machine.value
  if (!m) return
  state.value = 'pending'
  try {
    const all: Software[] = []
    let offset: number | null = 0
    while (offset !== null && all.length < MAX_ITEMS) {
      const from: number = offset
      const { data, error } = await api.GET('/machines/{id}/software', { params: { path: { id: m.id }, query: { limit: 200, offset: from } } })
      if (error || !data) {
        state.value = 'error'
        errorText.value = t(apiErrorKey(error))
        return
      }
      all.push(...data.items)
      offset = data.next_offset ?? null
    }
    items.value = all.sort((a, b) => a.name.localeCompare(b.name))
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
watch(() => machine.value?.id, () => void load(), { immediate: true })

const filtered = computed(() => {
  const q = search.value.trim().toLowerCase()
  if (!q) return items.value
  return items.value.filter((s) => [s.name, s.publisher ?? '', s.version ?? ''].some((v) => v.toLowerCase().includes(q)))
})

function installDate(value: string | null | undefined): string {
  if (!value) return ''
  // Le registre Windows donne souvent AAAAMMJJ : on l'affiche comme une date si c'en est une.
  const m = /^(\d{4})(\d{2})(\d{2})$/.exec(value)
  const date = m ? new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]))) : new Date(value)
  return Number.isNaN(date.getTime()) ? value : formatDate(date, locale.value)
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="flex items-center gap-3 flex-wrap">
      <span class="text-(--text-2) text-ui" data-test="software-count">{{ state === 'success' ? $t('devices.software.count', { shown: filtered.length, total: items.length }) : '' }}</span>
      <div class="flex-1" />
      <label class="flex items-center gap-2 w-[280px] h-[38px] px-3 rounded-(--radius-sm) bg-(--surface) border border-(--border) text-(--text-3)">
        <RmmIcon name="filter-list" :size="18" />
        <input v-model="search" class="flex-1 min-w-0 border-none bg-transparent outline-none text-(--text) text-ui" :placeholder="$t('devices.software.search')" :aria-label="$t('devices.software.search')" data-test="software-search">
      </label>
    </div>
    <div v-if="state === 'error'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="load-error">
      {{ $t('devices.software.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <div v-else class="rmm-card overflow-x-auto">
      <div class="min-w-[720px] rmm-list">
        <div class="rmm-list__head grid grid-cols-[minmax(220px,2fr)_minmax(160px,1.3fr)_140px_130px] gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)">
          <span>{{ $t('devices.software.columns.name') }}</span><span>{{ $t('devices.software.columns.publisher') }}</span><span>{{ $t('devices.software.columns.version') }}</span><span>{{ $t('devices.software.columns.installed') }}</span>
        </div>
        <div v-if="state === 'pending'" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
        <template v-else>
          <div v-for="(s, i) in filtered" :key="`${s.name}-${s.version}-${i}`" class="rmm-list__row grid grid-cols-[minmax(220px,2fr)_minmax(160px,1.3fr)_140px_130px] gap-4 items-center px-5 py-3 border-b border-(--border)" data-test="software-row">
            <span class="font-medium truncate" :title="s.name">{{ s.name }}</span>
            <span class="text-(--text-2) truncate" :data-label="$t('devices.software.columns.publisher')">{{ s.publisher }}</span>
            <span class="font-mono text-ui text-(--text-2) truncate" :data-label="$t('devices.software.columns.version')">{{ s.version }}</span>
            <span class="text-ui text-(--text-2)" :data-label="$t('devices.software.columns.installed')">{{ installDate(s.install_date) }}</span>
          </div>
          <div v-if="filtered.length === 0" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ items.length ? $t('devices.software.noMatch') : $t('devices.software.empty') }}</div>
        </template>
      </div>
    </div>
  </div>
</template>
