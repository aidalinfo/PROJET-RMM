<script setup lang="ts">
// Historique des exécutions de l'organisation (`GET /executions`), de la plus récente à la plus
// ancienne, 25 par page ; chaque ligne mène au détail (sortie, code de retour, durée par machine).
// `scheduledTaskId` : seulement les passages de cette tâche planifiée.
//
// Colonne « Résultat » (recette du 8/12, #125) : bilan rendu par la liste (« 3/4 réussis »), en rouge
// d'erreur dès qu'une machine a échoué (règle F). Au téléphone, la fiche n'a plus d'intitulés : le script
// en titre (police mono, 2 lignes), le résultat en haut à droite, puis « PowerShell · SYSTEM · 22:32 ».
import type { Schemas } from '@rmm/api-client'
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'

import ErrorState from '~/components/ErrorState.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import { resultIsError } from '~/utils/exit-code'
import { formatTime, intlLocale } from '~/utils/parc-format'
import { useRmmClient } from '~/utils/rmm-client'

const props = withDefaults(defineProps<{ pageSize?: number; authorName?: (id: string) => string; scheduledTaskId?: string }>(), { pageSize: 25, authorName: undefined, scheduledTaskId: undefined })
const { t, locale } = useI18n()
const client = useRmmClient()

const items = ref<Schemas['ExecutionDto'][]>([])
const offset = ref(0)
const nextOffset = ref<number | null>(null)
const loading = ref(true)
const failed = ref(false)

async function load(at: number) {
  loading.value = true
  try {
    const { data, error } = await client.GET('/executions', { params: { query: { limit: props.pageSize, offset: at || undefined, scheduled_task_id: props.scheduledTaskId } } })
    failed.value = !!error
    items.value = data?.items ?? []
    nextOffset.value = data?.next_offset ?? null
    offset.value = at
  } catch {
    // API injoignable : état d'erreur avec « Réessayer ».
    failed.value = true
    items.value = []
  } finally {
    loading.value = false
  }
}
onMounted(() => load(0))

const dateFmt = computed(() => new Intl.DateTimeFormat(locale.value === 'en' ? 'en-GB' : 'fr-FR', { dateStyle: 'medium', timeStyle: 'short' }))
const firstLine = (script: string) => script.split(/\r?\n/).find((l) => l.trim())?.trim() ?? ''
const page = computed(() => Math.floor(offset.value / props.pageSize) + 1)
// Tient dans la carte de 960 px de la console à 1 280 px (#125) : 804 px de pistes, 6 gouttières, 2 retraits.
const cols = 'grid-cols-[130px_minmax(180px,2fr)_100px_150px_minmax(110px,1fr)_110px_24px]'

type Execution = Schemas['ExecutionDto']

/** Bilan de la colonne « Résultat » : « 3/4 réussis », « En cours », ou « — » sans bilan. */
function resultText(e: Execution): string {
  const r = e.results
  if (!r) return '—'
  if (r.total === 0) return t('executions.history.resultEmpty')
  if (r.active > 0) return t('executions.history.resultRunning')
  return t('executions.history.resultCount', { succeeded: r.succeeded, total: r.total }, r.succeeded)
}

/** Heure seule le jour même, sinon jour, mois et heure : la ligne 2 de la fiche reste courte. */
function shortWhen(value: string): string {
  const date = new Date(value)
  if (date.toDateString() === new Date().toDateString()) return formatTime(date, locale.value)
  return new Intl.DateTimeFormat(intlLocale(locale.value), { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(date)
}

/** Ligne 2 de la fiche au téléphone, sans intitulé. */
function metaLine(e: Execution): string {
  return [t(`executions.shell.${e.shell}`), t(`executions.context.${e.context}`), shortWhen(e.created_at)].join(' · ')
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <div class="rmm-card overflow-x-auto">
      <div class="min-w-[940px] rmm-list">
        <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
          <span>{{ t('executions.history.date') }}</span><span>{{ t('executions.history.script') }}</span><span>{{ t('executions.history.shell') }}</span><span>{{ t('executions.history.context') }}</span><span>{{ t('executions.history.author') }}</span><span>{{ t('executions.history.result') }}</span><span />
        </div>
        <ErrorState v-if="failed" :title="t('executions.history.loadError')" @retry="load(offset)" />
        <template v-else-if="loading && !items.length">
          <div v-for="i in 4" :key="i" class="rmm-list__row rmm-list__row--dense grid gap-4 items-center px-5 border-b border-(--border)" :class="cols">
            <div class="h-3 w-24 rounded bg-(--surface-2)" /><div class="h-3 w-48 rounded bg-(--surface-2)" /><div class="h-3 w-16 rounded bg-(--surface-2)" /><div class="h-3 w-24 rounded bg-(--surface-2)" /><div class="h-3 w-20 rounded bg-(--surface-2)" /><div class="h-3 w-16 rounded bg-(--surface-2)" /><span />
          </div>
        </template>
        <div v-else-if="!items.length" class="px-5 py-16 text-center text-(--text-2)">{{ t('executions.history.empty') }}</div>
        <NuxtLink
          v-for="e in items"
          :key="e.id"
          :to="`/executions/${e.id}`"
          class="rmm-list__row rmm-list__row--dense grid gap-4 items-center px-5 border-b border-(--border) text-(--text) no-underline hover:no-underline hover:bg-(--surface-2)"
          :class="cols"
          :data-execution="e.id"
        >
          <span class="rmm-list__desktop text-ui text-(--text-2)">{{ dateFmt.format(new Date(e.created_at)) }}</span>
          <span class="rmm-list__name rmm-list__title font-mono text-ui truncate" data-test="execution-script">{{ firstLine(e.script) }}</span>
          <span class="rmm-list__desktop"><span class="rmm-pill bg-(--surface-2) text-(--text)">{{ t(`executions.shell.${e.shell}`) }}</span></span>
          <span class="rmm-list__desktop flex items-center gap-1.5 text-ui"><RmmIcon :name="e.context === 'system' ? 'shield' : 'person'" :size="16" class="text-(--text-2)" />{{ t(`executions.context.${e.context}`) }}</span>
          <span class="rmm-list__desktop text-ui text-(--text-2) truncate">{{ authorName ? authorName(e.author) : e.author }}</span>
          <span class="rmm-list__state text-ui whitespace-nowrap" :class="resultIsError(e.results) ? 'text-(--err) font-medium' : 'text-(--text-2)'" data-test="execution-result">{{ resultText(e) }}</span>
          <span class="rmm-list__meta sm:hidden" data-test="execution-meta">{{ metaLine(e) }}</span>
          <RmmIcon name="chevron-right" :size="18" class="rmm-list__desktop text-(--text-3)" />
        </NuxtLink>
      </div>
    </div>
    <div class="flex items-center justify-end gap-2 text-ui text-(--text-2)">
      <span class="font-mono">{{ t('executions.history.page', { page }) }}</span>
      <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="offset === 0 || loading" :title="t('executions.history.previous')" @click="load(Math.max(0, offset - pageSize))">
        <RmmIcon name="chevron-left" :size="18" />
      </button>
      <button type="button" class="rmm-btn h-8! px-2.5!" :disabled="nextOffset === null || loading" :title="t('executions.history.next')" @click="nextOffset !== null && load(nextOffset)">
        <RmmIcon name="chevron-right" :size="18" />
      </button>
    </div>
  </div>
</template>
