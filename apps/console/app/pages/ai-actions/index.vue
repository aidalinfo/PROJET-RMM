<script setup lang="ts">
// Actions des agents IA (MCP v2, spec 2026-11-30-mcp-v2-actions §4.6) : demandes en attente de
// l'organisation active, puis l'historique. Chaque demande s'ouvre sur sa propre page, où elle se lit en
// entier et se tranche : volontairement, aucune validation groupée (« tout valider ») ici (§5).
// Une session de dépannage visuel ouverte (spec §10) s'arrête aussi d'ici (« Arrêter la session »).
import type { Schemas } from '@rmm/api-client'

import { apiErrorKey } from '~/utils/api-errors'
import { formatRelative } from '~/utils/parc-format'

type AiAction = Schemas['AiActionDto']

const HISTORY_PAGE = 20
const PENDING_PAGE = 100

const { t, locale } = useI18n()
const api = useRmmClient()
const { activeOrganizationId } = useConsole()
const { can, status: meStatus } = useRmmMe()
const labels = useAiActionLabels()

useBreadcrumbs(['nav.aiActions'])
useHead({ title: () => t('aiActions.title') })

const pending = ref<AiAction[]>([])
const history = ref<AiAction[]>([])
const historyNext = ref<number | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)
const loadingMore = ref(false)
let seq = 0

async function load() {
  const mine = ++seq
  state.value = 'pending'
  try {
    const [p, h] = await Promise.all([
      api.GET('/ai-actions', { params: { query: { status: 'pending', limit: PENDING_PAGE } } }),
      api.GET('/ai-actions', { params: { query: { limit: HISTORY_PAGE, offset: 0 } } }),
      labels.load(),
    ])
    if (mine !== seq) return
    if (p.error || !p.data || h.error || !h.data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(p.error ?? h.error))
      return
    }
    pending.value = p.data.items
    history.value = h.data.items.filter((a) => a.status !== 'pending')
    historyNext.value = h.data.next_offset ?? null
    state.value = 'success'
  } catch (e) {
    if (mine !== seq) return
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}

async function more() {
  if (historyNext.value === null || loadingMore.value) return
  loadingMore.value = true
  const mine = seq
  try {
    const { data, error } = await api.GET('/ai-actions', { params: { query: { limit: HISTORY_PAGE, offset: historyNext.value } } })
    if (mine !== seq) return
    if (error || !data) {
      errorText.value = t(apiErrorKey(error))
      return
    }
    history.value = [...history.value, ...data.items.filter((a) => a.status !== 'pending')]
    historyNext.value = data.next_offset ?? null
  } catch (e) {
    errorText.value = t(apiErrorKey(e))
  } finally {
    loadingMore.value = false
  }
}

// Organisation active connue après le premier rendu, ou changée : la liste est la sienne.
watch(activeOrganizationId, (org) => {
  if (org) void load()
}, { immediate: true })

const toast = useToast()
const stopping = ref<string | null>(null)

/** Arrête la session de dépannage visuel ouverte d'une demande, sans quitter la liste. */
async function stopSession(a: AiAction) {
  if (stopping.value) return
  stopping.value = a.id
  try {
    const { data, error } = await api.POST('/ai-actions/{id}/stop', { params: { path: { id: a.id } } })
    if (data) {
      history.value = history.value.map((item) => (item.id === data.id ? data : item))
      toast.add({ title: t('aiActions.detail.stoppedToast'), icon: 'i-material-symbols-check-circle-outline-rounded' })
      return
    }
    toast.add({ title: t(apiErrorKey(error)), color: 'error' })
    await load()
  } catch (e) {
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    stopping.value = null
  }
}

const forbidden = computed(() => meStatus.value === 'success' && !can('run_commands'))

const STATUS_TONE: Record<AiAction['status'], string> = {
  pending: 'bg-(--warn-soft) text-(--warn)',
  approving: 'bg-(--warn-soft) text-(--warn)',
  approved: 'bg-(--ok-soft) text-(--ok)',
  refused: 'bg-(--err-soft) text-(--err)',
  expired: 'bg-(--surface-2) text-(--text-2)',
  cancelled: 'bg-(--surface-2) text-(--text-2)',
}

const sections = computed(() => [
  { key: 'pending', title: t('aiActions.pending'), items: pending.value, empty: t('aiActions.emptyPending') },
  { key: 'history', title: t('aiActions.history'), items: history.value, empty: t('aiActions.emptyHistory') },
])
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex flex-col gap-1.5">
      <h1 class="rmm-h1">{{ $t('aiActions.title') }}</h1>
      <p class="m-0 text-(--text-2)">{{ $t('aiActions.subtitle') }}</p>
      <p class="m-0 text-ui text-(--text-3)" data-test="one-by-one">{{ $t('aiActions.oneByOne') }}</p>
    </div>

    <div v-if="forbidden" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('aiActions.forbidden') }}</div>
    <div v-else-if="state === 'error'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="load-error">
      {{ $t('aiActions.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <div v-else-if="state === 'pending'" class="rmm-card px-5 py-16 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <section v-for="section in sections" :key="section.key" class="flex flex-col gap-2.5" :data-test="`section-${section.key}`">
        <div class="flex gap-2 text-ui font-semibold text-(--text-2)">{{ section.title }}<span class="font-normal text-(--text-3)">{{ section.items.length }}</span></div>
        <div v-if="section.items.length === 0" class="rmm-card px-5 py-8 text-center text-(--text-2)" :data-test="`empty-${section.key}`">{{ section.empty }}</div>
        <div v-else class="rmm-card">
          <NuxtLink
            v-for="(a, i) in section.items"
            :key="a.id"
            :to="`/ai-actions/${a.id}`"
            class="flex items-center gap-4 px-5 py-3.5 text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
            :class="i > 0 ? 'border-t border-(--border)' : ''"
            data-test="ai-action-row"
          >
            <span class="size-8 grid place-items-center rounded-(--radius-sm) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon :name="a.kind === 'execution' ? 'terminal' : 'desktop-windows'" :size="18" /></span>
            <span class="flex-1 min-w-0 flex flex-col gap-0.5">
              <span class="flex items-center gap-2 flex-wrap font-medium">
                {{ $t(`aiActions.kind.${a.kind}`) }}
                <span v-if="a.mine" class="rmm-pill bg-(--accent-soft) text-(--accent-strong)" data-test="mine">{{ $t('aiActions.mine') }}</span>
              </span>
              <span class="text-ui text-(--text-2) truncate">{{ $t('aiActions.detail.clientAgent', { name: labels.client(a.client_id) }) }} · {{ labels.person(a.requested_by) }}</span>
              <span class="text-small text-(--text-3)">{{ $t('aiActions.summary', { machines: a.machines.length, when: formatRelative(a.created_at, locale) }) }}</span>
            </span>
            <template v-if="a.session_open">
              <span class="rmm-pill bg-(--warn-soft) text-(--warn)" data-test="session-live">{{ $t('aiActions.sessionLive') }}</span>
              <button type="button" class="rmm-btn rmm-btn--danger" :disabled="stopping !== null" data-test="stop-session" @click.prevent.stop="stopSession(a)">
                <RmmIcon name="stop-circle" :size="18" />{{ $t('aiActions.stop') }}
              </button>
            </template>
            <span class="rmm-pill" :class="STATUS_TONE[a.status]" data-test="status">{{ $t(`aiActions.status.${a.status}`) }}</span>
            <RmmIcon name="chevron-right" :size="18" class="text-(--text-3)" />
          </NuxtLink>
        </div>
      </section>
      <div v-if="historyNext !== null" class="flex justify-end">
        <button type="button" class="rmm-btn" :disabled="loadingMore" data-test="history-more" @click="more">{{ $t('aiActions.more') }}</button>
      </div>
    </template>
  </div>
</template>
