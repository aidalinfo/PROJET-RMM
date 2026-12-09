<script setup lang="ts">
// Événements › Sessions terminal (ADR 0024) : enregistrements du contenu des sessions terminal de
// l'organisation, du plus récent au plus ancien, filtrables par appareil, membre qui a ouvert la session
// et dates (`GET /terminal-recordings`, capacité view_audit : owner, admin). Les filtres vivent dans
// l'URL. Chaque ligne mène à la relecture (`/terminal-recordings/{id}`), dont la lecture est auditée.
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { startOfLocalDay } from '~/utils/audit-query'
import type { FilterChip } from '~/utils/filter-chips'
import { formatBytes, formatDateTime } from '~/utils/parc-format'
import { formatClock } from '~/utils/terminal-recording'

type Recording = Schemas['TerminalRecordingDto']

const PAGE_SIZE = 50
const DAY_RE = /^\d{4}-\d{2}-\d{2}$/

const { t, locale } = useI18n()
const api = useRmmClient()
const route = useRoute()
const router = useRouter()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.events', 'audit.tabs.terminalSessions'])
useHead({ title: () => t('terminalRecordings.title') })

function one(value: unknown): string {
  const v = Array.isArray(value) ? value[0] : value
  return typeof v === 'string' ? v : ''
}

const filters = computed(() => {
  const offset = Number.parseInt(one(route.query.offset), 10)
  const since = one(route.query.since)
  const until = one(route.query.until)
  return {
    machine: one(route.query.machine_id).slice(0, 64),
    user: one(route.query.user_id).slice(0, 100),
    since: DAY_RE.test(since) ? since : '',
    until: DAY_RE.test(until) ? until : '',
    offset: Number.isFinite(offset) && offset > 0 ? offset : 0,
  }
})
type Filters = (typeof filters)['value']

function update(patch: Partial<Filters>) {
  const next = { ...filters.value, offset: 0, ...patch }
  const query: Record<string, string> = {}
  if (next.machine) query.machine_id = next.machine
  if (next.user) query.user_id = next.user
  if (next.since) query.since = next.since
  if (next.until) query.until = next.until
  if (next.offset > 0) query.offset = String(next.offset)
  void router.replace({ path: route.path, query })
}

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

/** Paramètres de l'API : `until` est exclu, on passe le lendemain du jour choisi. */
const apiQuery = computed(() => {
  const f = filters.value
  const q: { limit: number; offset: number; machine_id?: string; user_id?: string; since?: string; until?: string } = { limit: PAGE_SIZE, offset: f.offset }
  if (f.machine && UUID_RE.test(f.machine)) q.machine_id = f.machine
  if (f.user) q.user_id = f.user
  if (f.since) q.since = startOfLocalDay(f.since)
  if (f.until) {
    const [y, m, d] = f.until.split('-').map(Number)
    q.until = new Date(y ?? 1970, (m ?? 1) - 1, (d ?? 1) + 1).toISOString()
  }
  return q
})

// Un seul modèle à toutes les largeurs (#125, arbitrages de la designeuse) : la recherche (l'appareil)
// reste visible ; utilisateur et dates sont dans « Filtres », qui compte ceux qui sont posés, et chacun
// s'affiche en étiquette retirable sous la barre.
const filtersOpen = ref(false)
const SECONDARY = ['user', 'since', 'until'] as const
const extraFilterCount = computed(() => SECONDARY.filter((k) => filters.value[k]).length)
function chipValue(k: (typeof SECONDARY)[number]): string {
  const value = filters.value[k]
  if (k === 'user') return members.value.find((m) => m.userId === value)?.label ?? value
  return value
}
const filterChips = computed<FilterChip[]>(() =>
  SECONDARY.filter((k) => filters.value[k]).map((k) => ({ key: k, label: t('common.filterChip', { label: t(`terminalRecordings.filters.${k}`), value: chipValue(k) }) })),
)
function removeFilter(key: string) {
  if ((SECONDARY as readonly string[]).includes(key)) update({ [key]: '' } as Partial<Filters>)
}

// Champ texte : appliqué après une courte pause.
const machine = ref(filters.value.machine)
let timer: ReturnType<typeof setTimeout> | undefined
watch(machine, () => {
  clearTimeout(timer)
  timer = setTimeout(() => update({ machine: machine.value.trim() }), 300)
})
onBeforeUnmount(() => clearTimeout(timer))

const items = ref<Recording[]>([])
const nextOffset = ref<number | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)
let seq = 0

async function load() {
  const mine = ++seq
  state.value = 'pending'
  try {
    const { data, error } = await api.GET('/terminal-recordings', { params: { query: apiQuery.value } })
    if (mine !== seq) return
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    items.value = data.items
    nextOffset.value = data.next_offset ?? null
    state.value = 'success'
  } catch (e) {
    if (mine !== seq) return
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
const allowed = computed(() => meStatus.value !== 'success' || can('view_audit'))
watch(
  () => (allowed.value ? JSON.stringify(apiQuery.value) : null),
  (key) => {
    if (key !== null) void load()
  },
  { immediate: true },
)

// Noms des membres : liste de l'organisation servie par la console ; à défaut, l'identifiant.
const members = ref<{ userId: string; label: string }[]>([])
onMounted(async () => {
  try {
    const list = await $fetch<{ userId: string; name: string; email: string }[]>('/api/console/members')
    members.value = list.map((m) => ({ userId: m.userId, label: m.name || m.email }))
  } catch {
    members.value = []
  }
})
function memberName(id: string): string {
  return members.value.find((m) => m.userId === id)?.label ?? id
}

function durationOf(r: Recording): string | null {
  if (!r.closed_at) return null
  return formatClock(new Date(r.closed_at).getTime() - new Date(r.opened_at).getTime())
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex flex-col gap-1.5">
      <h1 class="rmm-h1">{{ $t('audit.title') }}</h1>
      <p class="m-0 text-(--text-2)">{{ $t('terminalRecordings.subtitle') }}</p>
    </div>

    <AuditTabs active="terminalSessions" />

    <div class="flex items-center gap-3 flex-wrap">
      <label class="flex items-center gap-2 w-[300px] max-sm:w-full h-[38px] px-3 rounded-(--radius-sm) bg-(--surface) border border-(--border) text-(--text-3)">
        <RmmIcon name="search" :size="18" />
        <input v-model="machine" class="flex-1 min-w-0 border-none bg-transparent outline-none text-(--text) text-ui font-mono" :placeholder="$t('terminalRecordings.filters.machineSearch')" :aria-label="$t('terminalRecordings.filters.machine')" data-test="filter-machine">
      </label>
      <FilterPanel v-model:open="filtersOpen" :count="extraFilterCount">
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('terminalRecordings.filters.user') }}</span>
          <select class="rmm-input cursor-pointer" :value="filters.user" data-test="filter-user" @change="update({ user: ($event.target as HTMLSelectElement).value })">
            <option value="">{{ $t('terminalRecordings.filters.anyUser') }}</option>
            <option v-for="m in members" :key="m.userId" :value="m.userId">{{ m.label }}</option>
          </select>
        </label>
        <div class="grid grid-cols-2 gap-3">
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('terminalRecordings.filters.since') }}</span>
            <input type="date" class="rmm-input" :value="filters.since" data-test="filter-since" @change="update({ since: ($event.target as HTMLInputElement).value })">
          </label>
          <label class="flex flex-col gap-1.5">
            <span class="rmm-label">{{ $t('terminalRecordings.filters.until') }}</span>
            <input type="date" class="rmm-input" :value="filters.until" data-test="filter-until" @change="update({ until: ($event.target as HTMLInputElement).value })">
          </label>
        </div>
      </FilterPanel>
    </div>

    <FilterChips :chips="filterChips" @remove="removeFilter" />

    <div v-if="!allowed" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('parc.forbidden') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('terminalRecordings.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
    <div v-else-if="state === 'pending' && items.length === 0" class="rmm-card px-5 py-16 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <div v-else-if="items.length === 0" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('terminalRecordings.empty') }}</div>
    <div v-else class="rmm-card overflow-x-auto" :class="state === 'pending' ? 'opacity-60' : ''">
      <table class="rmm-list w-full text-ui border-collapse">
        <thead class="rmm-list__head">
          <tr class="text-left text-(--text-2)">
            <th class="px-5 py-3 font-medium">{{ $t('terminalRecordings.columns.openedAt') }}</th>
            <th class="px-3 py-3 font-medium">{{ $t('terminalRecordings.columns.machine') }}</th>
            <th class="px-3 py-3 font-medium">{{ $t('terminalRecordings.columns.user') }}</th>
            <th class="px-3 py-3 font-medium">{{ $t('terminalRecordings.columns.shell') }}</th>
            <th class="px-3 py-3 font-medium">{{ $t('terminalRecordings.columns.duration') }}</th>
            <th class="px-5 py-3 font-medium">{{ $t('terminalRecordings.columns.size') }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="r in items" :key="r.id" class="rmm-list__row border-t border-(--border)" data-test="recording-row">
            <td class="px-5 py-3 whitespace-nowrap">
              <NuxtLink :to="`/terminal-recordings/${r.id}`" data-test="recording-link">{{ formatDateTime(r.opened_at, locale) }}</NuxtLink>
            </td>
            <td :data-label="$t('terminalRecordings.columns.machine')" class="px-3 py-3">
              <NuxtLink :to="`/devices/${r.machine_id}`">{{ r.machine_name ?? r.machine_id.slice(0, 8) }}</NuxtLink>
            </td>
            <td :data-label="$t('terminalRecordings.columns.user')" class="px-3 py-3">{{ memberName(r.opened_by) }}</td>
            <td :data-label="$t('terminalRecordings.columns.shell')" class="px-3 py-3 whitespace-nowrap">{{ $t(`executions.shell.${r.shell}`) }} · {{ $t(`executions.context.${r.context}`) }}</td>
            <td :data-label="$t('terminalRecordings.columns.duration')" class="px-3 py-3 whitespace-nowrap font-mono">
              <span v-if="durationOf(r) !== null">{{ durationOf(r) }}</span>
              <span v-else class="rmm-pill bg-(--accent-soft) text-(--accent-strong)">{{ $t('terminalRecordings.ongoing') }}</span>
            </td>
            <td :data-label="$t('terminalRecordings.columns.size')" class="px-5 py-3 whitespace-nowrap">
              {{ $t('terminalRecordings.size', { shown: formatBytes(r.bytes_out, locale), typed: formatBytes(r.bytes_in, locale) }) }}
              <span v-if="r.truncated" class="rmm-pill bg-(--warn-soft) text-(--warn) ml-2" data-test="recording-truncated">{{ $t('terminalRecordings.truncated') }}</span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <div v-if="allowed && (filters.offset > 0 || nextOffset !== null)" class="flex justify-end gap-2">
      <button type="button" class="rmm-btn" :disabled="filters.offset === 0" data-test="recordings-previous" @click="update({ offset: Math.max(0, filters.offset - PAGE_SIZE) })"><RmmIcon name="chevron-left" :size="18" />{{ $t('parc.previous') }}</button>
      <button type="button" class="rmm-btn" :disabled="nextOffset === null" data-test="recordings-next" @click="update({ offset: nextOffset ?? filters.offset })">{{ $t('parc.next') }}<RmmIcon name="chevron-right" :size="18" /></button>
    </div>
  </div>
</template>
