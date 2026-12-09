<script setup lang="ts">
// Journaux d'événements Windows d'une machine (lot 3 ; lot 0 critère 4). Absent de la maquette (écart
// E17) : écran conçu dans son langage (filtres en segments et pastilles, tableau, tiroir de détail).
// - L'agent pagine (critère 3) : une page à la fois, `next_cursor` pour la suivante ; jamais tout le
//   journal. « Précédent » rejoue le curseur de la page d'avant, gardé par la console.
// - Le journal Security n'est proposé qu'avec la capacité `read_security_log` (critère 5) ; une
//   lecture refusée par le serveur affiche un message clair.
// - Export CSV ou JSON (critère 4), avec les mêmes filtres, champs d'origine.
// - Un événement que l'agent n'a pas su analyser arrive réduit (#104) : marqueur « Illisible » à la
//   place du niveau, ID non lu, et « date illisible » quand sa date ne se lit pas (jamais 1970).
// À brancher dans un onglet du détail d'appareil : `<EventLogViewer :machine-id="id" />`.
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

import ErrorState from '~/components/ErrorState.vue'
import EventDetail from '~/components/EventDetail.vue'
import EventLevelPill from '~/components/EventLevelPill.vue'
import EventReducedPill from '~/components/EventReducedPill.vue'
import FilterChips from '~/components/FilterChips.vue'
import FormError from '~/components/FormError.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import RmmMoreMenu from '~/components/RmmMoreMenu.vue'
import { useCapabilities } from '~/composables/useCapabilities'
import {
  DEFAULT_PAGE_SIZE,
  emptyFilters,
  EVENT_LEVELS,
  EVENT_LOGS,
  type EventLevel,
  type EventLogFilters,
  type EventLogName,
  eventLogErrorText,
  type EventRecord,
  type ExportFormat,
  exportFileName,
  exportQuery,
  lastDayErrors,
  readQuery,
  saveBlob,
  validateFilters,
} from '~/utils/event-log-query'
import type { FilterChip } from '~/utils/filter-chips'
import type { MoreMenuItem } from '~/utils/more-menu'
import { useRmmClient } from '~/utils/rmm-client'

const props = withDefaults(defineProps<{ machineId: string; machineName?: string | null; initialLog?: EventLogName; pageSize?: number }>(), {
  machineName: null,
  initialLog: 'system',
  pageSize: DEFAULT_PAGE_SIZE,
})

const { t, locale } = useI18n()
const client = useRmmClient()
const { has } = useCapabilities()

const draft = ref<EventLogFilters>(emptyFilters(props.initialLog))
const applied = ref<EventLogFilters>(emptyFilters(props.initialLog))
/** Curseurs des pages ouvertes : le dernier est celui de la page affichée (`null` = la plus récente). */
const cursors = ref<(number | null)[]>([null])
const records = ref<EventRecord[]>([])
const nextCursor = ref<number | null>(null)
const agentPageSize = ref<number | null>(null)
const loading = ref(false)
const loadError = ref<string | null>(null)
const filterError = ref<string | null>(null)
const selected = ref<EventRecord | null>(null)
const exporting = ref<ExportFormat | null>(null)
const exportError = ref<string | null>(null)

// Au téléphone (#125, arbitrages 5 et 6) : le choix du journal et le niveau (menu déroulant « Tous les
// niveaux ») restent visibles ; sources, identifiants et dates passent dans « Filtres », qui compte ceux
// qui sont posés, et chacun s'affiche en étiquette retirable. « 24 h d'erreurs » et les exports sont dans
// le menu « ⋯ ».
const filtersOpen = ref(false)
const SECONDARY_FILTERS = ['providers', 'eventIds', 'since', 'until'] as const
type SecondaryFilter = (typeof SECONDARY_FILTERS)[number]
const activeFilterCount = computed(() => SECONDARY_FILTERS.filter((k) => applied.value[k].trim()).length)
const filterChips = computed<FilterChip[]>(() =>
  SECONDARY_FILTERS.filter((k) => applied.value[k].trim()).map((k) => ({
    key: k,
    label: t('common.filterChip', { label: t(`events.filters.${k}`), value: k === 'since' || k === 'until' ? chipDate(applied.value[k]) : applied.value[k].trim() }),
  })),
)
function chipDate(value: string): string {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value : dateFmt.value.format(date)
}
function removeFilter(key: string) {
  if (!(SECONDARY_FILTERS as readonly string[]).includes(key)) return
  apply({ ...applied.value, levels: [...applied.value.levels], [key as SecondaryFilter]: '' })
}

/** Valeur du menu déroulant des niveaux : `''` (tous), un niveau, ou `multi` quand plusieurs sont posés. */
const levelChoice = computed(() => {
  const levels = applied.value.levels
  if (levels.length === 0) return ''
  return levels.length === 1 ? (levels[0] as string) : 'multi'
})
function chooseLevel(value: string) {
  if (value === 'multi') return
  apply({ ...draft.value, levels: value ? [value as EventLevel] : [] })
}

const moreItems = computed<MoreMenuItem[]>(() => [
  { label: t('events.filters.lastDayErrors'), icon: 'i-material-symbols-error-outline-rounded', test: 'more-last-day', onSelect: lastDay },
  ...(['csv', 'json'] as const).map((f) => ({ label: t(`events.export.${f}`), icon: 'i-material-symbols-download-outline-rounded', disabled: exporting.value !== null, test: `more-export-${f}`, onSelect: () => void exportLog(f) })),
])

const logs = computed(() => EVENT_LOGS.filter((l) => l !== 'security' || has('read_security_log')))
const page = computed(() => cursors.value.length)

async function load() {
  loading.value = true
  loadError.value = null
  const cursor = cursors.value[cursors.value.length - 1] ?? null
  try {
    const { data, error, response } = await client.GET('/machines/{id}/event-logs', {
      params: { path: { id: props.machineId }, query: readQuery(applied.value, cursor, props.pageSize) },
    })
    if (!data) {
      records.value = []
      nextCursor.value = null
      loadError.value = eventLogErrorText(error, response.status, t)
      return
    }
    records.value = data.records
    nextCursor.value = data.next_cursor ?? null
    agentPageSize.value = data.page_size
  } catch {
    records.value = []
    loadError.value = t('events.errors.generic')
  } finally {
    loading.value = false
  }
}

function apply(filters: EventLogFilters = draft.value) {
  const problem = validateFilters(filters)
  if (problem) {
    filterError.value = t(`events.filters.problems.${problem}`)
    return
  }
  filterError.value = null
  draft.value = { ...filters, levels: [...filters.levels] }
  applied.value = { ...filters, levels: [...filters.levels] }
  cursors.value = [null]
  void load()
}

function lastDay() {
  apply(lastDayErrors(draft.value))
}

function resetFilters() {
  apply(emptyFilters(draft.value.log === 'channel' ? 'system' : draft.value.log))
}

function selectLog(log: EventLogName) {
  draft.value = { ...draft.value, log }
  if (log !== 'channel') apply()
}

function toggleLevel(level: EventLevel) {
  const levels = draft.value.levels.includes(level) ? draft.value.levels.filter((l) => l !== level) : [...draft.value.levels, level]
  apply({ ...draft.value, levels })
}

function next() {
  if (nextCursor.value === null || loading.value) return
  cursors.value = [...cursors.value, nextCursor.value]
  void load()
}

function previous() {
  if (cursors.value.length <= 1 || loading.value) return
  cursors.value = cursors.value.slice(0, -1)
  void load()
}

async function exportLog(format: ExportFormat) {
  exporting.value = format
  exportError.value = null
  try {
    const { data, error, response } = await client.GET('/machines/{id}/event-logs/export', {
      params: { path: { id: props.machineId }, query: exportQuery(applied.value, format) },
      parseAs: 'blob',
    })
    if (!data) {
      exportError.value = eventLogErrorText(error, response.status, t)
      return
    }
    const logName = applied.value.log === 'channel' ? applied.value.channel : applied.value.log
    const base = `${props.machineName ?? props.machineId}-${logName}-${new Date().toISOString().slice(0, 10)}`
    saveBlob(data as Blob, exportFileName(response.headers.get('Content-Disposition'), base, format))
  } catch {
    exportError.value = t('events.errors.generic')
  } finally {
    exporting.value = null
  }
}

onMounted(load)
watch(
  () => props.machineId,
  () => {
    cursors.value = [null]
    selected.value = null
    void load()
  },
)
// La capacité Security peut arriver après le premier rendu : un journal Security sélectionné sans elle
// est ramené sur System.
watch(logs, (available) => {
  if (!available.includes(draft.value.log)) selectLog('system')
})

const dateFmt = computed(() => new Intl.DateTimeFormat(locale.value === 'en' ? 'en-GB' : 'fr-FR', { dateStyle: 'short', timeStyle: 'medium' }))
const firstLine = (message: string | null | undefined) => (message ?? '').split(/\r?\n/).find((l) => l.trim())?.trim() ?? ''
const cols = 'grid-cols-[130px_170px_minmax(160px,1fr)_80px_minmax(240px,2.4fr)]'
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- Le journal n'est pas un filtre mais de la navigation (#125, arbitrage de la designeuse) : en tête,
         « Journal : Système ▾ », sur la ligne du titre au téléphone. -->
    <div class="flex items-center gap-3 flex-wrap" data-test="log-nav">
      <label class="flex items-center gap-2 min-w-0">
        <span class="rmm-h2 whitespace-nowrap">{{ t('events.logLabel') }}</span>
        <select class="rmm-input w-auto! font-semibold cursor-pointer" :value="draft.log" :aria-label="t('events.filters.log')" data-test="log-select" @change="selectLog(($event.target as HTMLSelectElement).value as EventLogName)">
          <option v-for="l in logs" :key="l" :value="l" :data-log="l">{{ t(`events.logs.${l}`) }}</option>
        </select>
      </label>
      <label v-if="draft.log === 'channel'" class="flex items-center gap-2 w-[340px] max-sm:w-full h-[38px] px-3 rounded-(--radius-sm) bg-(--surface) border border-(--border) text-(--text-3)">
        <RmmIcon name="tune" :size="18" />
        <input v-model="draft.channel" class="flex-1 min-w-0 border-none bg-transparent outline-none text-(--text) text-ui font-mono" :placeholder="t('events.filters.channelPlaceholder')" :aria-label="t('events.filters.channel')" data-test="channel" @keydown.enter.prevent="apply()">
      </label>
    </div>
    <!-- Barre de filtres, identique à toutes les largeurs : le niveau est le seul filtre visible, à côté
         de « Filtres » ; sources, identifiants et dates sont dans « Filtres ». -->
    <div class="flex items-center gap-3 flex-wrap">
      <div class="flex gap-2 max-sm:w-full">
        <select
          class="rmm-input w-auto! max-sm:flex-1 min-w-0 cursor-pointer"
          :value="levelChoice"
          :aria-label="t('events.filters.level')"
          data-test="level-select"
          @change="chooseLevel(($event.target as HTMLSelectElement).value)"
        >
          <option value="">{{ t('events.filters.allLevels') }}</option>
          <option v-for="level in EVENT_LEVELS" :key="level" :value="level">{{ t(`events.levels.${level}`) }}</option>
          <option v-if="levelChoice === 'multi'" value="multi" disabled>{{ t('events.filters.levelsCount', { n: applied.levels.length }) }}</option>
        </select>
        <button type="button" class="rmm-btn shrink-0" :aria-expanded="filtersOpen" aria-controls="event-filters" data-test="filters-toggle" @click="filtersOpen = !filtersOpen">
          <RmmIcon name="tune" :size="18" />{{ activeFilterCount ? t('common.filtersCount', { n: activeFilterCount }) : t('common.filters') }}
        </button>
        <RmmMoreMenu trigger-class="rmm-icon-btn grid place-items-center rounded-(--radius-sm) border border-(--border) bg-(--surface) text-(--text-2) cursor-pointer hover:bg-(--surface-2) sm:hidden!" :items="moreItems" />
      </div>
      <span class="flex-1 max-sm:hidden" />
      <div class="flex gap-2.5 flex-wrap max-sm:hidden" data-test="secondary-actions">
        <button type="button" class="rmm-btn" data-test="last-day" @click="lastDay">
          <RmmIcon name="error" :size="18" />{{ t('events.filters.lastDayErrors') }}
        </button>
        <div class="flex gap-1">
          <button v-for="f in (['csv', 'json'] as const)" :key="f" type="button" class="rmm-btn" :disabled="exporting !== null" :data-export="f" @click="exportLog(f)">
            <RmmIcon name="download" :size="18" />{{ t(`events.export.${f}`) }}
          </button>
        </div>
      </div>
    </div>
    <FilterChips :chips="filterChips" @remove="removeFilter" />

    <div id="event-filters" class="rmm-card p-4 flex flex-col gap-3" :class="filtersOpen ? '' : 'hidden'" data-test="filters-panel">
      <div class="flex items-center gap-2 flex-wrap" data-test="level-pills">
        <span class="rmm-label mr-1">{{ t('events.filters.level') }}</span>
        <button
          v-for="level in EVENT_LEVELS"
          :key="level"
          type="button"
          class="inline-flex items-center gap-2 h-[30px] px-3 rounded-full border font-medium text-ui cursor-pointer whitespace-nowrap"
          :class="draft.levels.includes(level) ? 'border-(--accent) bg-(--accent-soft) text-(--accent-strong)' : 'border-(--border) bg-(--surface) text-(--text-2)'"
          :aria-pressed="draft.levels.includes(level)"
          :data-level-filter="level"
          @click="toggleLevel(level)"
        >
          {{ t(`events.levels.${level}`) }}
        </button>
      </div>
      <form class="grid grid-cols-[repeat(auto-fit,minmax(180px,1fr))] gap-3 items-end" @submit.prevent="apply()">
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ t('events.filters.providers') }}</span>
          <input v-model="draft.providers" class="rmm-input" :placeholder="t('events.filters.providersPlaceholder')" data-test="providers">
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ t('events.filters.eventIds') }}</span>
          <input v-model="draft.eventIds" class="rmm-input font-mono" inputmode="numeric" :placeholder="t('events.filters.eventIdsPlaceholder')" data-test="event-ids">
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ t('events.filters.since') }}</span>
          <input v-model="draft.since" type="datetime-local" class="rmm-input" data-test="since">
        </label>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ t('events.filters.until') }}</span>
          <input v-model="draft.until" type="datetime-local" class="rmm-input" data-test="until">
        </label>
        <div class="flex gap-2">
          <button type="submit" class="rmm-btn rmm-btn--primary flex-1" data-test="apply">{{ t('events.filters.apply') }}</button>
          <button type="button" class="rmm-btn" :title="t('events.filters.reset')" @click="resetFilters"><RmmIcon name="filter-alt-off" :size="18" /></button>
        </div>
      </form>
      <FormError :message="filterError" />
    </div>

    <FormError :message="exportError" />
    <div class="rmm-card overflow-x-auto">
      <div class="min-w-[900px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
          <span>{{ t('events.columns.level') }}</span><span>{{ t('events.columns.time') }}</span><span>{{ t('events.columns.provider') }}</span><span>{{ t('events.columns.eventId') }}</span><span>{{ t('events.columns.message') }}</span>
        </div>
        <template v-if="loading && !records.length">
          <div v-for="i in 5" :key="i" class="rmm-list__row grid gap-4 items-center px-5 py-3.5 border-b border-(--border)" :class="cols">
            <div class="h-3 w-16 rounded bg-(--surface-2)" /><div class="h-3 w-28 rounded bg-(--surface-2)" /><div class="h-3 w-32 rounded bg-(--surface-2)" /><div class="h-3 w-10 rounded bg-(--surface-2)" /><div class="h-3 w-64 rounded bg-(--surface-2)" />
          </div>
        </template>
        <div v-else-if="!records.length && !loadError" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ t('events.empty') }}</div>
        <button
          v-for="r in records"
          :key="`${r.log}-${r.record_id}`"
          type="button"
          class="rmm-list__row w-full grid gap-4 items-center px-5 py-3 border-b border-(--border) bg-transparent text-left cursor-pointer hover:bg-(--surface-2)"
          :class="[cols, loading ? 'opacity-60' : '']"
          :data-record="r.record_id"
          @click="selected = r"
        >
          <span><EventReducedPill v-if="r.reduced" /><EventLevelPill v-else :level="r.level" /></span>
          <span v-if="r.time_unknown" class="text-ui text-(--text-3) italic" :data-label="t('events.columns.time')" data-test="unknown-time">{{ t('events.unknownTime') }}</span>
          <span v-else class="text-ui text-(--text-2) font-mono" :data-label="t('events.columns.time')">{{ dateFmt.format(new Date(r.time_created)) }}</span>
          <span class="text-ui truncate" :data-label="t('events.columns.provider')">{{ r.provider }}</span>
          <span class="text-ui font-mono" :data-label="t('events.columns.eventId')">{{ r.reduced ? '—' : r.event_id }}</span>
          <span class="text-ui truncate" :data-label="t('events.columns.message')">{{ firstLine(r.message) }}</span>
        </button>
      </div>
    </div>

    <!-- Lecture en échec (#125, arbitrage du 9/12) : même modèle que les états d'erreur, à sa place sous la
         liste, dont les lignes déjà reçues restent affichées au-dessus. -->
    <ErrorState
      v-if="loadError"
      card
      compact
      :title="t('events.errors.title')"
      :detail="loadError === t('events.errors.generic') ? null : loadError"
      data-test="load-error"
      @retry="load"
    />

    <div class="flex items-center justify-end gap-2 text-ui text-(--text-2)">
      <span class="font-mono" data-test="page-info">{{ t('events.pagination.page', { page, size: agentPageSize ?? pageSize }) }}</span>
      <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="page <= 1 || loading" :title="t('events.pagination.newer')" data-test="previous" @click="previous">
        <RmmIcon name="chevron-left" :size="18" />
      </button>
      <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="nextCursor === null || loading" :title="t('events.pagination.older')" data-test="next" @click="next">
        <RmmIcon name="chevron-right" :size="18" />
      </button>
    </div>

    <EventDetail v-if="selected" :record="selected" @close="selected = null" />
  </div>
</template>
