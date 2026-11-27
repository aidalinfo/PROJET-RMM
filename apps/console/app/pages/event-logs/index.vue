<script setup lang="ts">
// Journaux d'événements Windows (lot 3) : choix de la machine (`?machine=<id>`), puis consultation
// paginée par l'agent. Les journaux sont lus à la demande sur la machine : elle doit être en ligne.
import type { Schemas } from '@rmm/api-client'

import EventLogViewer from '~/components/EventLogViewer.vue'
import { parseIdList } from '~/utils/execution-route'
import { useRmmClient } from '~/utils/rmm-client'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const client = useRmmClient()

useBreadcrumbs(['nav.eventLogs'])
useHead({ title: () => t('events.title') })

const machines = ref<Schemas['MachineDto'][]>([])
const total = ref(0)
const query = ref('')
const listError = ref(false)
const machineId = ref<string | null>(parseIdList(route.query.machine)[0] ?? null)

async function search() {
  try {
    const { data, error } = await client.GET('/machines', { params: { query: { os: 'windows', q: query.value.trim() || undefined, limit: 200 } } })
    listError.value = !!error
    machines.value = data?.items ?? []
    total.value = data?.total ?? 0
  } catch {
    listError.value = true
  }
}
await search()
let timer: ReturnType<typeof setTimeout> | undefined
watch(query, () => {
  clearTimeout(timer)
  timer = setTimeout(search, 250)
})

const current = ref<Schemas['MachineDto'] | null>(null)
async function resolveCurrent() {
  current.value = machines.value.find((m) => m.id === machineId.value) ?? null
  if (!current.value && machineId.value) {
    try {
      const { data } = await client.GET('/machines/{id}', { params: { path: { id: machineId.value } } })
      current.value = data ?? null
    } catch {
      current.value = null
    }
  }
}
await resolveCurrent()
watch(machineId, async (id) => {
  await router.replace({ query: { ...route.query, machine: id ?? undefined } })
  await resolveCurrent()
})
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex items-end justify-between gap-6 flex-wrap">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('events.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('events.subtitle') }}</p>
      </div>
      <div class="flex items-center gap-2 flex-wrap">
        <label class="flex items-center gap-2 w-[220px] h-[38px] px-3 rounded-(--radius-sm) bg-(--surface) border border-(--border) text-(--text-3)">
          <RmmIcon name="search" :size="18" />
          <input v-model="query" type="search" class="flex-1 min-w-0 border-none bg-transparent outline-none text-(--text) text-[13px]" :placeholder="$t('events.machine.search')" :aria-label="$t('events.machine.search')">
        </label>
        <select v-model="machineId" class="h-[38px] px-3 min-w-[240px] rounded-(--radius-sm) border border-(--border) bg-(--surface) cursor-pointer outline-none" :aria-label="$t('events.machine.label')">
          <option :value="null" disabled>{{ $t('events.machine.choose') }}</option>
          <option v-if="current && !machines.some((m) => m.id === current?.id)" :value="current.id">{{ current.hostname }}</option>
          <option v-for="m in machines" :key="m.id" :value="m.id">{{ m.status === 'online' ? m.hostname : $t('events.machine.offlineOption', { name: m.hostname }) }}</option>
        </select>
      </div>
    </div>
    <div v-if="listError" class="rmm-card px-5 py-10 text-center text-(--text-2)">
      {{ $t('events.machine.loadError') }}
      <button type="button" class="rmm-btn ml-3" @click="search">{{ $t('common.retry') }}</button>
    </div>
    <div v-if="!machineId" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ machines.length || query ? $t('events.machine.none') : $t('events.machine.noWindows') }}</div>
    <template v-else>
      <div v-if="current && current.status !== 'online'" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-[13px]" role="note">
        <RmmIcon name="cloud-off" :size="18" class="text-(--warn)" /><span>{{ $t('events.machine.offline', { name: current.hostname }) }}</span>
      </div>
      <EventLogViewer :machine-id="machineId" :machine-name="current?.hostname ?? null" />
    </template>
  </div>
</template>
