<script setup lang="ts">
// Journal d'audit de l'organisation (maquette §3.7 « Événements », CDC S8, lot 1 critère 3) : liste
// paginée, filtrable par famille d'action, acteur, cible, résultat et dates. Les filtres vivent dans
// l'URL (`/audit?target_kind=machine&target_id=…` pour l'historique d'un appareil).
//
// Route `/audit` et non `/events` : « événements » désigne aussi les journaux Windows (lot 3, E17).
//
// MCP v2 (spec 2026-11-30-mcp-v2-actions §9) : filtre « Agents IA » (`via=mcp`, combinable avec une
// catégorie) et, dans le détail d'un événement, le script intégral (`details.script`) en chasse fixe,
// tel qu'il a été proposé ou exécuté.
//
// Sessions terminal (ADR 0024) : onglet « Sessions terminal » (AuditTabs) et, sur `terminal.open`,
// `terminal.close` et `terminal.recording.*`, un lien « Revoir la session » vers l'enregistrement.
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { AUDIT_FAMILIES, AUDIT_OUTCOMES, AUDIT_TARGET_KINDS, auditFamily, auditRecordingId, parseAuditQuery, toAuditApiQuery, toAuditRouteQuery, type AuditFilters } from '~/utils/audit-query'
import type { FilterChip } from '~/utils/filter-chips'
import { formatDate, formatTime } from '~/utils/parc-format'

type Entry = Schemas['AuditEntryDto']

const { t, te, locale } = useI18n()
const api = useRmmClient()
const route = useRoute()
const router = useRouter()
const { can, status: meStatus } = useRmmMe()

useBreadcrumbs(['nav.events'])
useHead({ title: () => t('audit.title') })

const filters = computed(() => parseAuditQuery(route.query))
const familyOptions: AuditFilters['family'][] = ['', ...AUDIT_FAMILIES]
function update(patch: Partial<AuditFilters>) {
  const next = { ...filters.value, offset: 0, ...patch }
  void router.replace({ path: route.path, query: toAuditRouteQuery(next) })
}

// Panneau des filtres au téléphone (#125, point 4) ; le bouton compte ceux qui sont posés, hors résultat.
const filtersOpen = ref(false)
const extraFilterCount = computed(() => {
  const f = filters.value
  return [f.family, f.via, f.targetKind, f.targetId, f.actor, f.since, f.until].filter(Boolean).length
})

// Filtres posés, en étiquettes retirables au téléphone (#125, arbitrage 6).
const filterChips = computed<FilterChip[]>(() => {
  const f = filters.value
  const chips: FilterChip[] = []
  if (f.family) chips.push({ key: 'family', label: t(`audit.families.${f.family}`) })
  if (f.via) chips.push({ key: 'via', label: t('audit.via.mcp') })
  if (f.targetKind) chips.push({ key: 'targetKind', label: t('common.filterChip', { label: t('audit.filters.targetKind'), value: te(`audit.targetKind.${f.targetKind}`) ? t(`audit.targetKind.${f.targetKind}`) : f.targetKind }) })
  for (const key of ['targetId', 'actor', 'since', 'until'] as const) {
    if (f[key]) chips.push({ key, label: t('common.filterChip', { label: t(`audit.filters.${key}`), value: f[key] }) })
  }
  return chips
})
function removeFilter(key: string) {
  if (key === 'actor') actor.value = ''
  if (key === 'targetId') targetId.value = ''
  update({ [key]: '' } as Partial<AuditFilters>)
}

// Champs texte : appliqués après une courte pause.
const actor = ref(filters.value.actor)
const targetId = ref(filters.value.targetId)
let timer: ReturnType<typeof setTimeout> | undefined
watch([actor, targetId], () => {
  clearTimeout(timer)
  timer = setTimeout(() => update({ actor: actor.value.trim(), targetId: targetId.value.trim() }), 300)
})
onBeforeUnmount(() => clearTimeout(timer))

const entries = ref<Entry[]>([])
const nextOffset = ref<number | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)
let seq = 0

async function load() {
  const mine = ++seq
  state.value = 'pending'
  try {
    const { data, error } = await api.GET('/audit', { params: { query: toAuditApiQuery(filters.value) } })
    if (mine !== seq) return
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    entries.value = data.items
    nextOffset.value = data.next_offset ?? null
    state.value = 'success'
  } catch (e) {
    if (mine !== seq) return
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
watch(() => JSON.stringify(toAuditApiQuery(filters.value)), () => void load(), { immediate: true })

// Noms des membres (acteurs) : liste de l'organisation servie par la console ; à défaut, l'identifiant.
const members = ref<Record<string, string>>({})
onMounted(async () => {
  try {
    const list = await $fetch<{ userId: string; name: string; email: string }[]>('/api/console/members')
    members.value = Object.fromEntries(list.map((m) => [m.userId, m.name || m.email]))
  } catch {
    members.value = {}
  }
})

// Noms des postes visés (#125, point 8) : lus une fois par machine (`GET /machines/{id}`) ; une machine
// retirée du parc ou illisible garde le libellé « Appareil », sans lien. L'identifiant brut passe dans « Détails ».
const machineNames = ref<Record<string, string | null>>({})
async function resolveMachines(list: Entry[]) {
  const wanted = [...new Set(list.filter((e) => e.target_kind === 'machine' && e.target_id).map((e) => e.target_id as string))].filter((id) => !(id in machineNames.value))
  const found = await Promise.all(
    wanted.map(async (id): Promise<[string, string | null]> => {
      try {
        const { data } = await api.GET('/machines/{id}', { params: { path: { id } } })
        return [id, data?.hostname ?? null]
      } catch {
        return [id, null]
      }
    }),
  )
  if (found.length) machineNames.value = { ...machineNames.value, ...Object.fromEntries(found) }
}
watch(entries, (list) => void resolveMachines(list))

/** Cible lisible : le nom du poste en lien, sinon le type de cible. */
function targetOf(e: Entry): { label: string; to: string | null } {
  if (e.target_kind === 'machine' && e.target_id) {
    const name = machineNames.value[e.target_id]
    return name ? { label: name, to: `/devices/${e.target_id}` } : { label: t('audit.targetKind.machine'), to: null }
  }
  const kind = e.target_kind ?? ''
  return { label: te(`audit.targetKind.${kind}`) ? t(`audit.targetKind.${kind}`) : kind, to: null }
}

function actorLabel(e: Entry): string {
  if (e.actor_kind === 'user') return members.value[e.actor_id] ?? e.actor_id
  return t(`audit.actorKind.${e.actor_kind === 'agent' ? 'agent' : 'system'}`)
}

function actionLabel(action: string): string {
  const key = `audit.actions.${action}`
  return te(key) ? t(key) : action
}

const FAMILY_ICONS: Record<string, string> = {
  machine: 'computer',
  agent: 'sensors',
  group: 'folder',
  enrollment_token: 'key',
  ip_allowlist: 'lan',
  command: 'terminal',
  script: 'code',
  eventlog: 'receipt-long',
  authz: 'shield',
  operator_ip: 'block',
  ai_action: 'hub',
  ai_access: 'hub',
  mcp: 'hub',
  terminal: 'terminal',
  terminal_recording: 'terminal',
}
function iconFor(action: string): string {
  return FAMILY_ICONS[auditFamily(action)] ?? 'history'
}
const OUTCOME_TONE: Record<Entry['outcome'], string> = {
  success: 'bg-(--ok-soft) text-(--ok)',
  failure: 'bg-(--err-soft) text-(--err)',
  denied: 'bg-(--warn-soft) text-(--warn)',
}

const days = computed(() => {
  const groups: { label: string; items: Entry[] }[] = []
  for (const e of entries.value) {
    const label = formatDate(e.occurred_at, locale.value)
    const last = groups[groups.length - 1]
    if (last?.label === label) last.items.push(e)
    else groups.push({ label, items: [e] })
  }
  return groups
})

function detailsOf(e: Entry): Record<string, unknown> {
  return e.details && typeof e.details === 'object' ? (e.details as Record<string, unknown>) : {}
}

/** Script intégral consigné (`command.run`, `ai_action.proposed`), affiché à part. */
function scriptOf(e: Entry): string | null {
  const script = detailsOf(e).script
  return typeof script === 'string' ? script : null
}

/** Autres détails, sans le script (déjà affiché en entier au-dessus). */
function otherDetails(e: Entry): Record<string, unknown> | null {
  const rest = Object.fromEntries(Object.entries(detailsOf(e)).filter(([k]) => !(k === 'script' && scriptOf(e) !== null)))
  return Object.keys(rest).length > 0 ? rest : null
}

function hasDetails(e: Entry): boolean {
  return Object.keys(detailsOf(e)).length > 0 || !!e.target_id
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex flex-col gap-1.5">
      <h1 class="rmm-h1">{{ $t('audit.title') }}</h1>
      <p class="m-0 text-(--text-2)">{{ $t('audit.subtitle') }}</p>
    </div>

    <AuditTabs active="journal" />

    <!-- Au téléphone (#125, point 4), seul le choix du résultat (l'état) reste visible au-dessus du journal ;
         familles, Agents IA, cible, acteur et dates passent dans le panneau du bouton « Filtres ». -->
    <div id="audit-filters" class="flex items-center gap-2 flex-wrap" :class="filtersOpen ? '' : 'max-sm:hidden'" data-test="filters-panel">
      <div class="contents" role="radiogroup" :aria-label="$t('audit.filters.family')">
        <button
          v-for="f in familyOptions"
          :key="f"
          type="button"
          role="radio"
          :aria-checked="filters.family === f"
          class="inline-flex items-center h-[34px] px-3.5 rounded-full border font-medium cursor-pointer whitespace-nowrap"
          :class="filters.family === f ? 'border-(--text) bg-(--text) text-(--bg)' : 'border-(--border) bg-(--surface) text-(--text-2)'"
          :data-test="`family-${f || 'all'}`"
          @click="update({ family: f })"
        >
          {{ $t(`audit.families.${f || 'all'}`) }}
        </button>
      </div>
      <span class="w-px h-6 bg-(--border) mx-1" aria-hidden="true" />
      <button
        type="button"
        :aria-pressed="filters.via === 'mcp'"
        :title="$t('audit.filters.via')"
        class="inline-flex items-center gap-1.5 h-[34px] px-3.5 rounded-full border font-medium cursor-pointer whitespace-nowrap"
        :class="filters.via === 'mcp' ? 'border-(--accent) bg-(--accent-soft) text-(--accent-strong)' : 'border-(--border) bg-(--surface) text-(--text-2)'"
        data-test="via-mcp"
        @click="update({ via: filters.via === 'mcp' ? '' : 'mcp' })"
      >
        <RmmIcon name="hub" :size="16" />{{ $t('audit.via.mcp') }}
      </button>
    </div>

    <div class="flex items-end gap-3 flex-wrap">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('audit.filters.outcome') }}</span>
        <select class="rmm-input w-auto! cursor-pointer" :value="filters.outcome" data-test="filter-outcome" @change="update({ outcome: ($event.target as HTMLSelectElement).value as AuditFilters['outcome'] })">
          <option value="">{{ $t('audit.filters.anyOutcome') }}</option>
          <option v-for="o in AUDIT_OUTCOMES" :key="o" :value="o">{{ $t(`audit.outcome.${o}`) }}</option>
        </select>
      </label>
      <button type="button" class="sm:hidden! rmm-btn" :aria-expanded="filtersOpen" aria-controls="audit-filters" data-test="filters-toggle" @click="filtersOpen = !filtersOpen">
        <RmmIcon name="tune" :size="18" />{{ extraFilterCount ? $t('common.filtersCount', { n: extraFilterCount }) : $t('common.filters') }}
      </button>
      <label :class="filtersOpen ? '' : 'max-sm:hidden'" class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('audit.filters.targetKind') }}</span>
        <select class="rmm-input w-auto! cursor-pointer" :value="filters.targetKind" data-test="filter-target-kind" @change="update({ targetKind: ($event.target as HTMLSelectElement).value })">
          <option value="">{{ $t('audit.filters.anyTarget') }}</option>
          <option v-for="k in AUDIT_TARGET_KINDS" :key="k" :value="k">{{ $t(`audit.targetKind.${k}`) }}</option>
        </select>
      </label>
      <label :class="filtersOpen ? '' : 'max-sm:hidden'" class="flex flex-col gap-1.5 w-[220px]">
        <span class="rmm-label">{{ $t('audit.filters.targetId') }}</span>
        <input v-model="targetId" class="rmm-input font-mono text-ui" :placeholder="$t('audit.filters.idPlaceholder')" data-test="filter-target-id">
      </label>
      <label :class="filtersOpen ? '' : 'max-sm:hidden'" class="flex flex-col gap-1.5 w-[220px]">
        <span class="rmm-label">{{ $t('audit.filters.actor') }}</span>
        <input v-model="actor" class="rmm-input font-mono text-ui" :placeholder="$t('audit.filters.idPlaceholder')" data-test="filter-actor">
      </label>
      <label :class="filtersOpen ? '' : 'max-sm:hidden'" class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('audit.filters.since') }}</span>
        <input type="date" class="rmm-input w-auto!" :value="filters.since" data-test="filter-since" @change="update({ since: ($event.target as HTMLInputElement).value })">
      </label>
      <label :class="filtersOpen ? '' : 'max-sm:hidden'" class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('audit.filters.until') }}</span>
        <input type="date" class="rmm-input w-auto!" :value="filters.until" data-test="filter-until" @change="update({ until: ($event.target as HTMLInputElement).value })">
      </label>
    </div>

    <FilterChips class="sm:hidden" :chips="filterChips" @remove="removeFilter" />

    <div v-if="meStatus === 'success' && !can('view_audit')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('parc.forbidden') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('audit.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
    <div v-else-if="state === 'pending' && entries.length === 0" class="rmm-card px-5 py-16 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <div v-else-if="entries.length === 0" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ $t('audit.empty') }}</div>
    <template v-else>
      <div v-for="d in days" :key="d.label" class="flex flex-col gap-2.5" :class="state === 'pending' ? 'opacity-60' : ''">
        <div class="flex gap-2 text-ui font-semibold text-(--text-2)">{{ d.label }}<span class="font-normal text-(--text-3)">{{ d.items.length }}</span></div>
        <div class="rmm-card">
          <div v-for="(e, i) in d.items" :key="e.id" class="grid grid-cols-[56px_32px_minmax(0,1fr)_auto] items-start gap-4 px-5 py-3.5" :class="i > 0 ? 'border-t border-(--border)' : ''" data-test="audit-row">
            <span class="font-mono text-ui text-(--text-2) pt-1.5">{{ formatTime(e.occurred_at, locale) }}</span>
            <span class="size-8 grid place-items-center rounded-(--radius-sm)" :class="OUTCOME_TONE[e.outcome]"><RmmIcon :name="iconFor(e.action)" :size="18" /></span>
            <div class="min-w-0 flex flex-col gap-0.5 [overflow-wrap:anywhere]">
              <span>{{ actionLabel(e.action) }} <span class="font-mono text-small text-(--text-3)">{{ e.action }}</span></span>
              <!-- Le « · » termine l'élément qui le précède : au retour à la ligne, il ne commence jamais une ligne (#125). -->
              <span class="flex gap-x-1.5 flex-wrap text-ui text-(--text-2)" data-test="audit-meta">
                <span>{{ actorLabel(e) }}<span v-if="e.target_kind || e.source_ip" aria-hidden="true">&nbsp;·</span></span>
                <span v-if="e.target_kind" data-test="audit-target">
                  <NuxtLink v-if="targetOf(e).to" :to="targetOf(e).to!">{{ targetOf(e).label }}</NuxtLink><template v-else>{{ targetOf(e).label }}</template><span v-if="e.source_ip" aria-hidden="true">&nbsp;·</span>
                </span>
                <span v-if="e.source_ip" class="font-mono text-small">{{ e.source_ip }}</span>
              </span>
              <NuxtLink
                v-if="auditRecordingId(e.action, e.details) && can('view_audit')"
                :to="`/terminal-recordings/${auditRecordingId(e.action, e.details)}`"
                class="self-start text-ui"
                data-test="audit-replay"
              >
                {{ $t('audit.replay') }}
              </NuxtLink>
              <details v-if="hasDetails(e)" class="text-small text-(--text-2)">
                <summary class="cursor-pointer">{{ $t('audit.details') }}</summary>
                <span v-if="e.target_id" class="flex gap-1.5 flex-wrap mt-1.5" data-test="audit-target-id"><span class="text-(--text-3)">{{ $t('audit.targetIdLabel') }}</span><span class="font-mono">{{ e.target_id }}</span></span>
                <template v-if="scriptOf(e) !== null">
                  <span class="block mt-1.5 rmm-label">{{ $t('audit.script') }}</span>
                  <pre class="m-0 mt-1 max-h-[360px] overflow-auto px-3 py-2.5 rounded-(--radius-sm) bg-(--term-bg) text-[oklch(0.9_0.01_260)] font-mono text-small leading-[1.6] whitespace-pre" data-test="audit-script">{{ scriptOf(e) }}</pre>
                </template>
                <pre v-if="otherDetails(e)" class="m-0 mt-1.5 p-2.5 rounded-(--radius-sm) bg-(--surface-2) font-mono whitespace-pre-wrap break-all" data-test="audit-details">{{ JSON.stringify(otherDetails(e), null, 2) }}</pre>
              </details>
            </div>
            <span class="rmm-pill" :class="OUTCOME_TONE[e.outcome]">{{ $t(`audit.outcome.${e.outcome}`) }}</span>
          </div>
        </div>
      </div>
    </template>

    <div v-if="filters.offset > 0 || nextOffset !== null" class="flex justify-end gap-2">
      <button type="button" class="rmm-btn" :disabled="filters.offset === 0" data-test="audit-previous" @click="update({ offset: Math.max(0, filters.offset - filters.limit) })"><RmmIcon name="chevron-left" :size="18" />{{ $t('parc.previous') }}</button>
      <button type="button" class="rmm-btn" :disabled="nextOffset === null" data-test="audit-next" @click="update({ offset: nextOffset ?? filters.offset })">{{ $t('parc.next') }}<RmmIcon name="chevron-right" :size="18" /></button>
    </div>
  </div>
</template>
