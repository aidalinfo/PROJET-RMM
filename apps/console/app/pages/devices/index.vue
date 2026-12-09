<script setup lang="ts">
// « Appareils » (maquette §3.5, lot 1) : liste du parc filtrée côté serveur (`GET /machines`), 25 par
// page. Filtres, page, vue et sélection vivent dans l'URL (utils/device-query.ts) : la sélection est
// lisible par un autre écran sous `?selected=<id>,<id>`.
//
// « Exécuter un script » ouvre l'écran d'exécution avec la sélection (`/executions/new?machines=…`) ;
// « Déployer un paquet » et « Installer les correctifs », la création d'un déploiement (lot 5).
//
// Demandes d'aide (lot 13) : pastille sur l'appareil dont l'utilisateur demande de l'aide, et filtre
// « Demandes d'aide » (`?help=1`) avec leur nombre.
//
// Écarts (docs/console/maquette.md) : pas de filtre « Alertes » (N1, E14), ni « Réveiller » /
// « Redémarrer » (E23) ; l'API ne donne ni l'adresse IP ni l'utilisateur connecté dans la liste (ils sont
// dans l'inventaire de chaque machine) : les colonnes sont remplacées par la version de l'agent.
import type { Schemas } from '@rmm/api-client'

import { useGroupEditor, useMachineGroups } from '~/composables/useMachineGroups'
import { apiErrorKey } from '~/utils/api-errors'
import { DEVICE_PAGE_SIZE, MAX_SELECTION, OS_FAMILIES, parseDeviceQuery, toCsv, toDeviceQuery, toMachineQuery, type DeviceFilters } from '~/utils/device-query'
import { executionLink } from '~/utils/execution-route'
import type { FilterChip } from '~/utils/filter-chips'
import type { MoreMenuItem } from '~/utils/more-menu'
import { deploymentLink } from '~/utils/packages'
import { formatDateTime, formatRelative } from '~/utils/parc-format'

type Machine = Schemas['MachineDto']

const { t, locale } = useI18n()
const api = useRmmClient()
const route = useRoute()
const router = useRouter()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()
const { groups, groupName, reload: reloadGroups } = useMachineGroups()
const groupEditor = useGroupEditor()

useBreadcrumbs(['nav.devices'])
useHead({ title: () => t('devices.title') })

const filters = computed(() => parseDeviceQuery(route.query))
const currentGroup = computed(() => groups.value.find((g) => g.id === filters.value.group) ?? null)

function update(patch: Partial<DeviceFilters>, resetPage = true) {
  const next = { ...filters.value, ...patch }
  if (resetPage && !('page' in patch)) next.page = 1
  void router.replace({ path: route.path, query: toDeviceQuery(next) })
}

// Recherche : saisie locale, URL mise à jour après une courte pause.
const search = ref(filters.value.q)
const versionInput = ref(filters.value.version)
let searchTimer: ReturnType<typeof setTimeout> | undefined
watch([search, versionInput], () => {
  clearTimeout(searchTimer)
  searchTimer = setTimeout(() => update({ q: search.value, version: versionInput.value }), 250)
})
watch(
  () => [filters.value.q, filters.value.version],
  ([q, v]) => {
    if (q !== search.value.trim()) search.value = q ?? ''
    if (v !== versionInput.value.trim()) versionInput.value = v ?? ''
  },
)
onBeforeUnmount(() => clearTimeout(searchTimer))

// Données : la page courante et les compteurs des segments (deux requêtes `limit=1`).
const machines = ref<Machine[]>([])
const total = ref(0)
const counts = ref<{ online: number; offline: number } | null>(null)
/** Appareils dont l'utilisateur demande de l'aide, avec les autres filtres (lot 13). */
const helpCount = ref<number | null>(null)
const loadState = ref<'pending' | 'success' | 'error'>('pending')
const loadError = ref<string | null>(null)
const seenVersions = ref<string[]>([])
let requestSeq = 0

async function load() {
  const seq = ++requestSeq
  loadState.value = 'pending'
  loadError.value = null
  const f = filters.value
  try {
    const [page, online, offline, asking] = await Promise.all([
      api.GET('/machines', { params: { query: toMachineQuery(f) } }),
      api.GET('/machines', { params: { query: toMachineQuery(f, { status: 'online', limit: 1, offset: 0 }) } }),
      api.GET('/machines', { params: { query: toMachineQuery(f, { status: 'offline', limit: 1, offset: 0 }) } }),
      api.GET('/machines', { params: { query: toMachineQuery(f, { help_requested: true, limit: 1, offset: 0 }) } }),
    ])
    if (seq !== requestSeq) return
    if (page.error || !page.data) {
      loadState.value = 'error'
      loadError.value = t(apiErrorKey(page.error))
      return
    }
    machines.value = page.data.items
    total.value = page.data.total
    counts.value = online.data && offline.data ? { online: online.data.total, offline: offline.data.total } : null
    helpCount.value = asking?.data ? asking.data.total : null
    seenVersions.value = [...new Set([...seenVersions.value, ...page.data.items.map((m) => m.agent_version)])].sort()
    loadState.value = 'success'
  } catch (e) {
    if (seq !== requestSeq) return
    loadState.value = 'error'
    loadError.value = t(apiErrorKey(e))
  }
}

const listKey = computed(() => JSON.stringify({ ...toMachineQuery(filters.value) }))
watch(listKey, () => void load(), { immediate: true })

const pageCount = computed(() => Math.max(1, Math.ceil(total.value / DEVICE_PAGE_SIZE)))
const pageLabel = computed(() => {
  if (total.value === 0) return t('devices.pagination.none')
  const from = (filters.value.page - 1) * DEVICE_PAGE_SIZE + 1
  return t('devices.pagination.range', { from, to: Math.min(total.value, from + machines.value.length - 1), total: total.value })
})

const subtitle = computed(() => {
  if (!counts.value) return ''
  const all = counts.value.online + counts.value.offline
  return currentGroup.value
    ? t('devices.subtitleGroup', { total: all, online: counts.value.online })
    : t('devices.subtitle', { total: all, groups: groups.value.length, online: counts.value.online })
})

const statusOptions = computed(() => [
  { value: 'all', dot: 'bg-(--text-3)', count: counts.value ? counts.value.online + counts.value.offline : null },
  { value: 'online', dot: 'bg-(--ok)', count: counts.value?.online ?? null },
  { value: 'offline', dot: 'bg-(--border)', count: counts.value?.offline ?? null },
])

// Sélection multiple (URL `selected`).
const selected = computed(() => new Set(filters.value.selected))
const pageIds = computed(() => machines.value.map((m) => m.id))
const allOnPage = computed(() => pageIds.value.length > 0 && pageIds.value.every((id) => selected.value.has(id)))
const someOnPage = computed(() => pageIds.value.some((id) => selected.value.has(id)))

function setSelection(ids: string[]) {
  update({ selected: ids.slice(0, MAX_SELECTION) }, false)
}
function toggle(id: string) {
  const next = new Set(selected.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  setSelection([...next])
}
function toggleAll() {
  const next = new Set(selected.value)
  if (allOnPage.value) for (const id of pageIds.value) next.delete(id)
  else for (const id of pageIds.value) next.add(id)
  setSelection([...next])
}

// Déplacer la sélection vers un groupe (capacité manage_machines).
const moveOpen = ref(false)
const moveTarget = ref('')
const movePending = ref(false)
const moveError = ref<string | null>(null)
function openMove() {
  moveTarget.value = ''
  moveError.value = null
  moveOpen.value = true
}
async function moveSelection() {
  if (!moveTarget.value) return
  movePending.value = true
  moveError.value = null
  let failed = 0
  for (const id of filters.value.selected) {
    try {
      const { error } = await api.PUT('/machines/{id}/group', { params: { path: { id } }, body: { group_id: moveTarget.value } })
      if (error) failed++
    } catch {
      failed++
    }
  }
  movePending.value = false
  if (failed) {
    moveError.value = t('devices.move.partial', { failed, total: filters.value.selected.length })
  } else {
    toast.add({ title: t('devices.move.done', { n: filters.value.selected.length, group: groupName(moveTarget.value) }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    moveOpen.value = false
    setSelection([])
  }
  await Promise.all([load(), reloadGroups()])
}

// Export CSV des appareils qui répondent aux filtres (toutes les pages, 200 par requête).
const exporting = ref(false)
async function exportCsv() {
  exporting.value = true
  try {
    const rows: Machine[] = []
    let offset = 0
    while (rows.length < 10000) {
      const { data, error } = await api.GET('/machines', { params: { query: toMachineQuery(filters.value, { limit: 200, offset }) } })
      if (error || !data) throw error ?? new Error('export')
      rows.push(...data.items)
      if (data.next_offset === null || data.next_offset === undefined) break
      offset = data.next_offset
    }
    const header = ['hostname', 'group', 'os', 'agentVersion', 'status', 'lastSeen', 'enrolled'].map((k) => t(`devices.csv.${k}`))
    const lines = rows.map((m) => [m.hostname, groupName(m.group_id), osLabel(m), m.agent_version, m.disabled_at ? t('devices.status.disabled') : t(`devices.status.${m.status}`), m.last_seen_at ?? '', m.enrolled_at])
    const blob = new Blob([`﻿${toCsv([header, ...lines])}`], { type: 'text/csv;charset=utf-8' })
    const a = document.createElement('a')
    a.href = URL.createObjectURL(blob)
    a.download = t('devices.csv.filename')
    a.click()
    URL.revokeObjectURL(a.href)
  } catch (e) {
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    exporting.value = false
  }
}

// En-tête (#125) : « Ajouter un appareil » reste le seul bouton principal ; logiciels, jetons d'enrôlement et
// export passent dans le menu « ⋯ ».
const moreItems = computed<MoreMenuItem[]>(() => {
  const items: MoreMenuItem[] = [
    { label: t('software.action'), icon: 'i-material-symbols-apps-outline-rounded', to: '/devices/software', test: 'more-software' },
  ]
  if (can('manage_enrollment')) items.push({ label: t('enrollment.tokensAction'), icon: 'i-material-symbols-key-outline-rounded', to: '/devices/enrollment', test: 'more-enrollment' })
  items.push({ label: t('devices.export'), icon: 'i-material-symbols-download-outline-rounded', disabled: exporting.value || total.value === 0, test: 'more-export', onSelect: () => void exportCsv() })
  return items
})

function osLabel(m: Machine): string {
  return [m.os_name, m.os_version].filter(Boolean).join(' ') || (m.os_family ? t(`devices.os.${m.os_family}`) : t('devices.unknownOs'))
}
function lastSeen(m: Machine): string {
  if (m.status === 'online' && !m.disabled_at) return t('devices.now')
  return m.last_seen_at ? formatRelative(m.last_seen_at, locale.value) : t('devices.never')
}

function openDevice(m: Machine) {
  void navigateTo(`/devices/${m.id}`)
}

const addOpen = ref(false)
// Panneau des filtres au téléphone (#125, point 4) ; le bouton « Filtres » compte ceux qui sont posés.
const filtersOpen = ref(false)
const extraFilterCount = computed(() => [filters.value.help, filters.value.os, filters.value.group, filters.value.version, filters.value.disabled].filter(Boolean).length)
// Filtres posés hors filtre principal, en étiquettes retirables au téléphone (#125, arbitrage 6).
const filterChips = computed<FilterChip[]>(() => {
  const f = filters.value
  const chips: FilterChip[] = []
  if (f.help) chips.push({ key: 'help', label: t('devices.help.filter') })
  if (f.os) chips.push({ key: 'os', label: t(`devices.os.${f.os}`) })
  if (f.group) chips.push({ key: 'group', label: groupName(f.group) })
  if (f.version) chips.push({ key: 'version', label: t('common.filterChip', { label: t('devices.filters.version'), value: f.version }) })
  if (f.disabled) chips.push({ key: 'disabled', label: t('devices.filters.includeDisabled') })
  return chips
})
function removeFilter(key: string) {
  if (key === 'help') update({ help: false })
  else if (key === 'os') update({ os: '' })
  else if (key === 'group') update({ group: '' })
  else if (key === 'version') {
    versionInput.value = ''
    update({ version: '' })
  } else if (key === 'disabled') update({ disabled: false })
}
// Demandes d'aide en attente (#125, arbitrage 7) : le filtre est dans « Filtres » au téléphone, mais un
// bandeau « N demandes d'aide » reste visible tant qu'il y en a ; un clic applique le filtre.
const helpBanner = computed(() => !filters.value.help && (helpCount.value ?? 0) > 0)

const hasFilters = computed(() => !!(filters.value.q || filters.value.status !== 'all' || filters.value.os || filters.value.version || filters.value.help))
const emptyText = computed(() => (currentGroup.value && !hasFilters.value ? t('devices.emptyGroup') : hasFilters.value ? t('devices.emptyFiltered') : t('devices.empty')))
// Point 1 de #125 : la liste tient dans sa carte. Sous 1 360 px (carte de 952 px à 1 280 px), la colonne Agent
// est masquée : 778 px de pistes, 5 gouttières, 2 retraits = 898 px. À partir de 1 360 px (carte de 1 032 px),
// elle revient : 888 px de pistes, 6 gouttières, 2 retraits = 1 024 px.
const columns = 'grid-cols-[28px_minmax(200px,2.2fr)_minmax(140px,1.3fr)_minmax(150px,1.3fr)_130px_minmax(130px,1fr)] min-[1360px]:grid-cols-[28px_minmax(200px,2.2fr)_minmax(140px,1.3fr)_minmax(150px,1.3fr)_110px_130px_minmax(130px,1fr)]'
const agentColumn = 'hidden min-[1360px]:block'
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="rmm-page-head" data-test="page-head">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1 flex items-center gap-3">
          {{ currentGroup ? currentGroup.name : $t('devices.title') }}
          <button v-if="currentGroup && can('manage_machines')" type="button" class="rmm-icon-btn grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" :title="$t('groups.editTitle')" data-test="edit-group" @click="groupEditor.edit(currentGroup)">
            <RmmIcon name="edit" :size="18" />
          </button>
        </h1>
        <p class="m-0 text-(--text-2) min-h-[1.5em]">
          {{ subtitle }}
          <span v-if="currentGroup" class="ml-2 text-(--text-3)">· {{ $t(`groups.consent.short.${currentGroup.consent_mode}`) }}</span>
        </p>
      </div>
      <div class="flex gap-2.5">
        <button v-if="can('manage_enrollment')" type="button" class="rmm-btn rmm-btn--primary" data-test="add-device" @click="addOpen = true"><RmmIcon name="add" :size="18" />{{ $t('enrollment.addDevice') }}</button>
        <RmmMoreMenu :items="moreItems" />
      </div>
    </div>

    <!-- Au téléphone (#125, point 4), seuls la recherche et le choix d'état restent visibles ; les autres
         filtres passent dans le panneau du bouton « Filtres ». Au bureau, le panneau s'efface (`sm:contents`)
         et ses filtres reprennent leur place dans la rangée (`sm:order-*`). -->
    <div class="flex items-center gap-3 flex-wrap">
      <div class="flex gap-0.5 p-[3px] rounded-[calc(var(--radius-sm)+3px)] bg-(--surface-2) sm:order-1" role="radiogroup" :aria-label="$t('devices.filters.status')">
        <button
          v-for="o in statusOptions"
          :key="o.value"
          type="button"
          role="radio"
          :aria-checked="filters.status === o.value"
          class="flex items-center gap-2 h-8 px-3 rounded-(--radius-sm) font-medium cursor-pointer whitespace-nowrap"
          :class="filters.status === o.value ? 'bg-(--surface) text-(--text) shadow-[0_1px_2px_oklch(0_0_0/.08)]' : 'bg-transparent text-(--text-2)'"
          :data-test="`status-${o.value}`"
          @click="update({ status: o.value as DeviceFilters['status'] })"
        >
          <span class="size-[7px] rounded-full" :class="o.dot" />{{ $t(`devices.filters.${o.value}`) }}
          <span v-if="o.count !== null" class="font-mono text-small text-(--text-3)">{{ o.count }}</span>
        </button>
      </div>
      <div class="flex items-center gap-2 max-sm:w-full max-sm:order-first sm:contents">
        <label class="flex items-center gap-2 w-[240px] max-sm:flex-1 max-sm:w-auto h-[38px] px-3 rounded-(--radius-sm) bg-(--surface) border border-(--border) text-(--text-3) sm:order-4">
          <RmmIcon name="filter-list" :size="18" />
          <input v-model="search" class="flex-1 min-w-0 border-none bg-transparent outline-none text-(--text) text-ui" :placeholder="$t('devices.filters.search')" :aria-label="$t('devices.filters.search')" data-test="search">
        </label>
        <button
          type="button"
          class="sm:hidden! rmm-btn h-[38px]! shrink-0"
          :aria-expanded="filtersOpen"
          aria-controls="device-filters"
          data-test="filters-toggle"
          @click="filtersOpen = !filtersOpen"
        >
          <RmmIcon name="tune" :size="18" />{{ extraFilterCount ? $t('common.filtersCount', { n: extraFilterCount }) : $t('common.filters') }}
        </button>
      </div>
      <div class="flex-1 max-sm:hidden sm:order-3" />
      <div
        id="device-filters"
        class="sm:contents"
        :class="filtersOpen ? 'flex flex-wrap items-center gap-3 w-full p-3 rounded-(--radius) border border-(--border) bg-(--surface)' : 'hidden'"
        data-test="filters-panel"
      >
        <button
          type="button"
          :aria-pressed="filters.help"
          class="flex items-center gap-2 h-[38px] px-3 rounded-(--radius-sm) border font-medium cursor-pointer whitespace-nowrap sm:order-2"
          :class="filters.help ? 'border-(--accent) bg-(--accent-soft) text-(--accent-strong)' : 'border-(--border) bg-(--surface) text-(--text-2)'"
          data-test="filter-help"
          @click="update({ help: !filters.help })"
        >
          <RmmIcon name="help" :size="18" />{{ $t('devices.help.filter') }}
          <span v-if="helpCount !== null" class="font-mono text-small" :class="helpCount > 0 ? 'text-(--accent-strong)' : 'text-(--text-3)'" data-test="help-count">{{ helpCount }}</span>
        </button>
        <select class="rmm-input w-auto! max-sm:flex-1 h-[38px]! cursor-pointer sm:order-5" :value="filters.os" :aria-label="$t('devices.filters.os')" data-test="filter-os" @change="update({ os: ($event.target as HTMLSelectElement).value as DeviceFilters['os'] })">
          <option value="">{{ $t('devices.filters.allOs') }}</option>
          <option v-for="o in OS_FAMILIES" :key="o" :value="o">{{ $t(`devices.os.${o}`) }}</option>
        </select>
        <select class="rmm-input w-auto! max-sm:flex-1 h-[38px]! cursor-pointer max-w-[220px] max-sm:max-w-none sm:order-5" :value="filters.group" :aria-label="$t('devices.filters.group')" data-test="filter-group" @change="update({ group: ($event.target as HTMLSelectElement).value })">
          <option value="">{{ $t('devices.filters.allGroups') }}</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
        <label class="flex items-center gap-2 w-[150px] max-sm:flex-1 h-[38px] px-3 rounded-(--radius-sm) bg-(--surface) border border-(--border) text-(--text-3) sm:order-5">
          <RmmIcon name="deployed-code" :size="18" />
          <input v-model="versionInput" list="rmm-agent-versions" class="flex-1 min-w-0 border-none bg-transparent outline-none text-(--text) text-ui font-mono" :placeholder="$t('devices.filters.version')" :aria-label="$t('devices.filters.versionLabel')" data-test="filter-version">
          <datalist id="rmm-agent-versions"><option v-for="v in seenVersions" :key="v" :value="v" /></datalist>
        </label>
        <label class="flex items-center gap-2 text-ui text-(--text-2) cursor-pointer sm:order-5">
          <input type="checkbox" class="accent-(--accent)" :checked="filters.disabled" data-test="filter-disabled" @change="update({ disabled: ($event.target as HTMLInputElement).checked })">
          {{ $t('devices.filters.includeDisabled') }}
        </label>
        <div class="flex gap-0.5 p-[3px] rounded-[calc(var(--radius-sm)+3px)] bg-(--surface-2) sm:order-5">
          <button type="button" class="w-[34px] h-8 grid place-items-center rounded-(--radius-sm) cursor-pointer" :class="filters.view === 'list' ? 'bg-(--surface) text-(--text)' : 'bg-transparent text-(--text-2)'" :title="$t('devices.view.list')" :aria-label="$t('devices.view.list')" @click="update({ view: 'list' }, false)"><RmmIcon name="view-list" :size="19" /></button>
          <button type="button" class="w-[34px] h-8 grid place-items-center rounded-(--radius-sm) cursor-pointer" :class="filters.view === 'grid' ? 'bg-(--surface) text-(--text)' : 'bg-transparent text-(--text-2)'" :title="$t('devices.view.grid')" :aria-label="$t('devices.view.grid')" data-test="view-grid" @click="update({ view: 'grid' }, false)"><RmmIcon name="grid-view" :size="19" /></button>
        </div>
      </div>
    </div>

    <FilterChips class="sm:hidden" :chips="filterChips" @remove="removeFilter" />
    <button
      v-if="helpBanner"
      type="button"
      class="sm:hidden flex items-center gap-2.5 w-full px-3.5 py-3 rounded-(--radius-sm) border-0 bg-(--accent-soft) text-(--accent-strong) text-ui font-semibold text-left cursor-pointer"
      data-test="help-banner"
      @click="update({ help: true })"
    >
      <RmmIcon name="help" :size="20" /><span class="flex-1">{{ $t('devices.help.pending', { n: helpCount ?? 0 }, helpCount ?? 0) }}</span><RmmIcon name="chevron-right" :size="18" />
    </button>

    <div v-if="filters.selected.length" class="flex items-center gap-1 py-2 pl-[18px] pr-2.5 rounded-(--radius) bg-(--accent-soft) flex-wrap" data-test="selection-bar">
      <span class="font-semibold mr-3">{{ $t('devices.selection.count', { n: filters.selected.length }) }}</span>
      <NuxtLink v-if="can('run_commands')" :to="executionLink(filters.selected)" class="inline-flex items-center gap-1.5 h-[34px] px-3 rounded-(--radius-sm) text-(--text) font-medium no-underline hover:no-underline hover:bg-(--surface)" data-test="bulk-run">
        <RmmIcon name="code" :size="18" />{{ $t('devices.selection.run') }}
      </NuxtLink>
      <NuxtLink v-if="can('manage_packages')" :to="deploymentLink(filters.selected)" class="inline-flex items-center gap-1.5 h-[34px] px-3 rounded-(--radius-sm) text-(--text) font-medium no-underline hover:no-underline hover:bg-(--surface)" data-test="bulk-deploy">
        <RmmIcon name="deployed-code" :size="18" />{{ $t('devices.selection.deploy') }}
      </NuxtLink>
      <NuxtLink v-if="can('install_patches')" :to="deploymentLink(filters.selected, { kind: 'windows_updates' })" class="inline-flex items-center gap-1.5 h-[34px] px-3 rounded-(--radius-sm) text-(--text) font-medium no-underline hover:no-underline hover:bg-(--surface)" data-test="bulk-updates">
        <RmmIcon name="update" :size="18" />{{ $t('devices.selection.updates') }}
      </NuxtLink>
      <button v-if="can('manage_machines')" type="button" class="inline-flex items-center gap-1.5 h-[34px] px-3 rounded-(--radius-sm) bg-transparent text-(--text) font-medium cursor-pointer hover:bg-(--surface)" data-test="bulk-move" @click="openMove">
        <RmmIcon name="drive-file-move" :size="18" />{{ $t('devices.selection.move') }}
      </button>
      <div class="flex-1" />
      <button type="button" class="h-[34px] px-3 rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface)" data-test="clear-selection" @click="setSelection([])">{{ $t('devices.selection.clear') }}</button>
    </div>

    <div v-if="meStatus === 'success' && !can('view_machines')" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('parc.forbidden') }}</div>
    <ErrorState v-else-if="loadState === 'error'" card :title="$t('devices.loadError')" :detail="loadError" data-test="load-error" @retry="load" />
    <template v-else-if="filters.view === 'list'">
      <div class="rmm-card overflow-x-auto">
        <div class="min-w-[898px] min-[1360px]:min-w-[1024px] rmm-list">
          <div class="rmm-list__head rmm-list__head--tools grid items-center gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="columns">
            <RmmCheckbox class="rmm-list__keep" :checked="allOnPage" :indeterminate="someOnPage" :label="$t('devices.selection.page')" data-test="select-page" @toggle="toggleAll" />
            <span>{{ $t('devices.columns.device') }}</span><span>{{ $t('devices.columns.group') }}</span><span>{{ $t('devices.columns.os') }}</span><span :class="agentColumn">{{ $t('devices.columns.agent') }}</span><span>{{ $t('devices.columns.lastSeen') }}</span><span>{{ $t('devices.columns.status') }}</span>
          </div>
          <template v-if="loadState === 'pending' && machines.length === 0">
            <div v-for="i in 6" :key="i" class="rmm-list__row rmm-list__row--dense grid items-center gap-4 px-5 border-b border-(--border)" :class="columns" data-test="skeleton">
              <span /><div class="flex items-center gap-3"><div class="size-[38px] rounded-(--radius-sm) bg-(--surface-2)" /><div class="h-3 w-36 rounded bg-(--surface-2)" /></div>
              <div class="h-3 w-24 rounded bg-(--surface-2)" /><div class="h-3 w-28 rounded bg-(--surface-2)" /><div class="h-3 w-14 rounded bg-(--surface-2)" :class="agentColumn" /><div class="h-3 w-20 rounded bg-(--surface-2)" /><div class="h-3 w-16 rounded bg-(--surface-2)" />
            </div>
          </template>
          <div
            v-for="m in machines"
            :key="m.id"
            class="rmm-list__row rmm-list__row--dense grid items-center gap-4 px-5 border-b border-(--border) cursor-pointer hover:bg-(--surface-2)"
            :class="[columns, selected.has(m.id) ? 'bg-(--accent-soft)/40' : '', loadState === 'pending' ? 'opacity-60' : '']"
            data-test="device-row"
            @click="openDevice(m)"
          >
            <RmmCheckbox class="rmm-list__inline" :checked="selected.has(m.id)" :label="$t('devices.selection.one', { name: m.hostname })" @toggle="toggle(m.id)" />
            <div class="rmm-list__name flex items-center gap-3 min-w-0">
              <DeviceIcon :os="m.os_family" :online="m.status === 'online'" :disabled="!!m.disabled_at" />
              <div class="min-w-0">
                <div class="flex items-center gap-2 min-w-0">
                  <NuxtLink :to="`/devices/${m.id}`" class="rmm-list__link rmm-list__title block font-semibold truncate text-(--text) no-underline hover:underline" @click.stop>{{ m.hostname }}</NuxtLink>
                  <HelpRequestBadge v-if="m.help_request" :requested-at="m.help_request.requested_at" />
                </div>
                <div class="text-ui text-(--text-2) truncate">{{ m.domain || $t('devices.noDomain') }}</div>
              </div>
            </div>
            <span class="rmm-list__desktop text-(--text-2) truncate" :data-label="$t('devices.columns.group')">{{ groupName(m.group_id) }}</span>
            <span class="rmm-list__desktop truncate" :data-label="$t('devices.columns.os')">{{ osLabel(m) }}</span>
            <span class="rmm-list__desktop font-mono text-ui text-(--text-2) truncate" :class="agentColumn" :data-label="$t('devices.columns.agent')">{{ m.agent_version }}</span>
            <span class="rmm-list__desktop text-(--text-2) whitespace-nowrap" :title="formatDateTime(m.last_seen_at, locale)" :data-label="$t('devices.columns.lastSeen')">{{ lastSeen(m) }}</span>
            <span class="rmm-list__state" :data-label="$t('devices.columns.status')"><DeviceStatusPill :status="m.status" :disabled="!!m.disabled_at" /></span>
            <span class="rmm-list__meta sm:hidden" data-test="device-meta">{{ osLabel(m) }} · {{ lastSeen(m) }}</span>
          </div>
          <div v-if="loadState === 'success' && machines.length === 0" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">
            {{ emptyText }}
          </div>
        </div>
      </div>
    </template>
    <template v-else>
      <div class="grid grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-4">
        <div
          v-for="m in machines"
          :key="m.id"
          class="flex flex-col gap-4 p-5 rmm-card cursor-pointer hover:border-(--accent)"
          :class="selected.has(m.id) ? 'border-(--accent)!' : ''"
          data-test="device-card"
          @click="openDevice(m)"
        >
          <div class="flex items-start justify-between">
            <DeviceIcon :os="m.os_family" :online="m.status === 'online'" :disabled="!!m.disabled_at" size="md" />
            <RmmCheckbox :checked="selected.has(m.id)" :label="$t('devices.selection.one', { name: m.hostname })" @toggle="toggle(m.id)" />
          </div>
          <div class="min-w-0"><NuxtLink :to="`/devices/${m.id}`" class="block font-semibold truncate text-(--text) no-underline hover:underline" @click.stop>{{ m.hostname }}</NuxtLink><div class="text-ui text-(--text-2) truncate">{{ groupName(m.group_id) }}</div></div>
          <div class="flex flex-col gap-1 text-ui text-(--text-2)"><span class="truncate">{{ osLabel(m) }}</span><span class="font-mono">{{ m.agent_version }}</span></div>
          <span class="self-start flex items-center gap-2 flex-wrap"><DeviceStatusPill :status="m.status" :disabled="!!m.disabled_at" /><HelpRequestBadge v-if="m.help_request" :requested-at="m.help_request.requested_at" /></span>
        </div>
      </div>
      <div v-if="loadState === 'success' && machines.length === 0" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ emptyText }}</div>
    </template>

    <div class="flex items-center justify-between gap-4 text-(--text-2) text-ui">
      <span data-test="page-label">{{ pageLabel }}</span>
      <div class="flex items-center gap-2">
        <button type="button" class="rmm-icon-btn grid place-items-center rounded-(--radius-sm) border border-(--border) bg-(--surface) cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed" :disabled="filters.page <= 1" :title="$t('devices.pagination.previous')" @click="update({ page: filters.page - 1 }, false)"><RmmIcon name="chevron-left" :size="18" /></button>
        <span class="font-mono text-small min-w-14 text-center">{{ filters.page }} / {{ pageCount }}</span>
        <button type="button" class="rmm-icon-btn grid place-items-center rounded-(--radius-sm) border border-(--border) bg-(--surface) cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed" :disabled="filters.page >= pageCount" :title="$t('devices.pagination.next')" data-test="next-page" @click="update({ page: filters.page + 1 }, false)"><RmmIcon name="chevron-right" :size="18" /></button>
      </div>
    </div>

    <RmmModal
      v-model:open="moveOpen"
      icon="drive-file-move"
      width="480px"
      :title="$t('devices.move.title')"
      :description="$t('devices.move.description', { n: filters.selected.length })"
      :primary-label="$t('devices.move.submit')"
      :primary-disabled="!moveTarget || movePending"
      @primary="moveSelection"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('devices.move.target') }}</span>
        <select v-model="moveTarget" class="rmm-input cursor-pointer" data-test="move-target">
          <option value="" disabled>{{ $t('devices.move.choose') }}</option>
          <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
        </select>
      </label>
      <FormError :message="moveError" />
    </RmmModal>

    <EnrollmentCreateModal v-model:open="addOpen" :default-group="filters.group" />
  </div>
</template>
