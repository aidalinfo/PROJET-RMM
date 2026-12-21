<script setup lang="ts">
// Suivi d'une exécution, machine par machine : sortie, code de retour, durée et état, en direct par le
// flux SSE (`GET /executions/{id}/events`, lu par `fetch` pour porter le jeton). Une exécution terminée
// suit le même chemin : le serveur rend son `snapshot` puis `end`. À la fin, les résultats enregistrés
// font foi (un morceau de sortie peut arriver deux fois entre l'abonnement et la lecture de l'état).
// Annulation (lot 2 critère 3) : `POST /executions/{id}/cancel`, l'agent termine le processus.
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

import ErrorState from '~/components/ErrorState.vue'
import ExecutionStatusPill from '~/components/ExecutionStatusPill.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import { useCapabilities } from '~/composables/useCapabilities'
import { useMachines } from '~/composables/useMachines'
import DeletedMachinePill from '~/components/DeletedMachinePill.vue'
import { translateReason } from '~/utils/deployment-events'
import { exitCodeIsError } from '~/utils/exit-code'
import { applyEvent, finishedOutcome, fromResults, isActive, type MachineRun, outputText, resultOutcome, runPhase, type RunState, summarize, summaryParts, waitingReasons } from '~/utils/execution-state'
import { errorCode, useRmmClient } from '~/utils/rmm-client'
import { followExecution } from '~/utils/sse'

const props = withDefaults(defineProps<{ executionId: string; retryDelaysMs?: number[] }>(), { retryDelaysMs: undefined })
const emit = defineEmits<{ settled: [] }>()

const { t, locale } = useI18n()
const client = useRmmClient()
const { hasToStop } = useCapabilities()
const { resolve, nameOf } = useMachines()

const state = ref<RunState>({})
const phase = ref<'connecting' | 'live' | 'done' | 'error'>('connecting')
const failure = ref<string | null>(null)
const expanded = ref<Record<string, boolean>>({})
const cancelling = ref(false)
const cancelNotice = ref<string | null>(null)
const cancelError = ref<string | null>(null)
let controller: AbortController | null = null

const runs = computed<MachineRun[]>(() => Object.values(state.value))
const summary = computed(() => summarize(state.value))
const parts = computed(() => summaryParts(summary.value))
// En-tête (#125, arbitrage de la designeuse) : seules restent des machines en attente de leur retour →
// « En attente de rattrapage » et le motif réel rendu par le serveur, horloge fixe en avertissement,
// plus de pastille « En cours » ; tout annulé → « Exécution annulée », en gris. Terminée, l'icône et le
// texte suivent le bilan (recette du 9/12, écart E) : rouge s'il y a un échec, avertissement s'il reste
// une machine non exécutée, gris pour des annulées, coche verte seulement si tout a réussi.
const headerPhase = computed(() => {
  if (phase.value === 'connecting') return 'connecting'
  const p = runPhase(summary.value)
  return p === 'finished' ? finishedOutcome(summary.value) : p
})
const HEADER_ICON: Record<string, { cls: string; icon: string; spin: boolean }> = {
  connecting: { cls: 'bg-(--accent-soft) text-(--accent-strong)', icon: 'progress-activity', spin: false },
  running: { cls: 'bg-(--accent-soft) text-(--accent-strong)', icon: 'progress-activity', spin: true },
  waiting: { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'schedule', spin: false },
  cancelled: { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'block', spin: false },
  failed: { cls: 'bg-(--err-soft) text-(--err)', icon: 'error', spin: false },
  notRun: { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'cloud-off', spin: false },
  partial: { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'block', spin: false },
  succeeded: { cls: 'bg-(--ok-soft) text-(--ok)', icon: 'task-alt', spin: false },
}
const headerIcon = computed(() => HEADER_ICON[headerPhase.value] ?? HEADER_ICON.succeeded!)
// Sous-titre masqué quand il ne fait que répéter l'en-tête « En attente de rattrapage » (écart G).
const showSummary = computed(() => !(headerPhase.value === 'waiting' && parts.value.every((p) => p.kind === 'waiting')))
// Bandeau « rien n'a été mis en file » : seulement les machines hors ligne au lancement (sans motif du
// serveur) ; un passage planifié non exécuté dit son motif sur sa ligne.
const launchOffline = computed(() => runs.value.filter((r) => r.status === 'offline' && !r.failureReason).length)
// Annuler reste permis fonctionnalité « Scripts » coupée (ADR 0026, #311).
const canCancel = computed(() => hasToStop('run_commands') && phase.value !== 'done' && summary.value.active > 0)

async function reconcile() {
  const items = []
  let offset: number | undefined
  for (;;) {
    const { data } = await client.GET('/executions/{id}/results', { params: { path: { id: props.executionId }, query: { limit: 200, offset } } })
    if (!data) return
    items.push(...data.items)
    if (data.next_offset === undefined || data.next_offset === null) break
    offset = data.next_offset
  }
  state.value = fromResults(items)
}

async function start() {
  controller?.abort()
  controller = new AbortController()
  phase.value = 'connecting'
  failure.value = null
  const outcome = await followExecution(
    client,
    props.executionId,
    (event) => {
      state.value = applyEvent(state.value, event)
      if (event.type === 'snapshot') {
        phase.value = 'live'
        // Une machine retirée du parc n'a plus de détail (404) : son nom vient du résultat.
        void resolve(event.results.filter((r) => !r.machine_deleted && !r.hostname).map((r) => r.machine_id))
        // Rien à lire pour une machine en attente ou non exécutée : sa ligne reste repliée.
        if (event.results.length <= 3) for (const r of event.results) if (r.status !== 'queued' && r.status !== 'offline') expanded.value[r.machine_id] ??= true
      }
    },
    { signal: controller.signal, retryDelaysMs: props.retryDelaysMs },
  )
  if (outcome.kind === 'end') {
    try {
      await reconcile()
    } catch {
      // Lecture finale impossible : l'état reçu par le flux reste affiché.
      failure.value = null
    }
    phase.value = 'done'
    emit('settled')
  } else if (outcome.kind === 'failed') {
    phase.value = 'error'
    failure.value = outcome.code === 'not_found' || outcome.status === 404 ? t('executions.live.notFound') : t('executions.live.streamError')
  }
}

async function cancel() {
  cancelling.value = true
  cancelError.value = null
  try {
    const { data, error } = await client.POST('/executions/{id}/cancel', { params: { path: { id: props.executionId } } })
    if (data) cancelNotice.value = t('executions.live.cancelSent', { count: data.notified.length })
    else cancelError.value = errorCode(error) === 'forbidden' ? t('executions.errors.forbidden') : t('executions.errors.generic')
  } catch {
    cancelError.value = t('executions.errors.generic')
  } finally {
    cancelling.value = false
  }
}

onMounted(start)
watch(() => props.executionId, () => {
  state.value = {}
  cancelNotice.value = null
  void start()
})
onBeforeUnmount(() => controller?.abort())

function toggle(id: string) {
  expanded.value[id] = !expanded.value[id]
}

function duration(ms: number | null): string {
  if (ms === null) return '—'
  if (ms < 1000) return t('executions.live.ms', { n: ms })
  const s = ms / 1000
  if (s < 60) return t('executions.live.seconds', { n: new Intl.NumberFormat(locale.value, { maximumFractionDigits: 1 }).format(s) })
  return t('executions.live.minutes', { m: Math.floor(s / 60), s: Math.round(s % 60) })
}

/** Code de sortie en rouge d'erreur : seulement une machine en échec (état calculé, #125), jamais en file. */
function exitCodeIsRed(run: MachineRun): boolean {
  return exitCodeIsError(run.exitCode, run.exitCode !== null && resultOutcome(run.status, run.exitCode) === 'failed')
}

async function copy(run: MachineRun) {
  await navigator.clipboard?.writeText(outputText(run))
}

const headline = computed(() => {
  if (phase.value === 'connecting') return t('executions.live.connecting')
  const s = summary.value
  switch (headerPhase.value) {
    case 'waiting': {
      const reasons = waitingReasons(state.value).map((r) => t(`executions.live.waitingReasons.${r.reason}`, { n: r.count }, r.count))
      return t('executions.live.waiting', { reasons: reasons.join(', ') })
    }
    case 'running':
      return t('executions.live.running', { done: s.done, total: s.total })
    case 'cancelled':
      return t('executions.live.cancelledRun')
    case 'failed':
      return t('executions.live.finishedFailed', { n: s.failed, total: s.total })
    case 'notRun':
      return t('executions.live.finishedNotRun', { n: s.offline, total: s.total })
    case 'partial':
      return t('executions.live.finishedPartial', { n: s.succeeded, total: s.total })
    default:
      return t('executions.live.finishedSucceeded', { n: s.succeeded, total: s.total })
  }
})
</script>

<template>
  <section class="flex flex-col gap-3" :aria-label="t('executions.live.title')">
    <div class="flex items-center gap-3 flex-wrap">
      <span class="size-10 grid place-items-center rounded-(--radius-sm)" :class="headerIcon.cls" :data-phase="headerPhase" data-test="header-icon">
        <RmmIcon :name="headerIcon.icon" :size="22" :class="headerIcon.spin ? 'animate-spin' : ''" />
      </span>
      <div class="flex-1 min-w-0 flex flex-col">
        <h2 class="rmm-h2" data-test="headline">{{ headline }}</h2>
        <span v-if="showSummary" class="text-ui text-(--text-2)" data-test="summary"><template v-for="(part, i) in parts" :key="part.kind"><span :data-part="part.kind">{{ t(`executions.live.parts.${part.kind}`, { n: part.count }) }}</span><span v-if="i < parts.length - 1" aria-hidden="true"> · </span></template></span>
      </div>
      <button v-if="canCancel" type="button" class="rmm-btn rmm-btn--danger" :disabled="cancelling" data-test="cancel" @click="cancel">
        <RmmIcon name="stop-circle" :size="18" />{{ t('executions.live.cancel') }}
      </button>
    </div>

    <div v-if="cancelNotice" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--surface-2) text-ui" role="status" data-test="cancel-notice">
      <RmmIcon name="info" :size="18" class="text-(--text-2)" /><span>{{ cancelNotice }}</span>
    </div>
    <div v-if="cancelError" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-ui" role="alert">
      <RmmIcon name="error" :size="18" class="text-(--err)" /><span>{{ cancelError }}</span>
    </div>
    <div v-if="launchOffline" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" role="note" data-test="offline-notice">
      <RmmIcon name="cloud-off" :size="18" class="text-(--warn)" /><span>{{ t('executions.live.offlineNotice', { count: launchOffline }) }}</span>
    </div>
    <div class="rmm-card overflow-hidden">
      <div v-if="phase === 'connecting' && !runs.length" class="px-5 py-10 text-center text-(--text-2)">{{ t('executions.live.connecting') }}</div>
      <div v-else-if="!runs.length" class="px-5 py-10 text-center text-(--text-2)">{{ t('executions.live.noMachines') }}</div>
      <div v-for="(run, i) in runs" :key="run.machineId" :class="i ? 'border-t border-(--border)' : ''" :data-run="run.machineId">
        <button type="button" class="w-full grid grid-cols-[20px_minmax(0,1fr)_auto_110px_90px] max-sm:grid-cols-[20px_minmax(0,1fr)_auto] max-sm:gap-y-1 items-center gap-3 px-5 py-3 bg-transparent text-left cursor-pointer hover:bg-(--surface-2)" :aria-expanded="!!expanded[run.machineId]" @click="toggle(run.machineId)">
          <RmmIcon name="chevron-right" :size="18" class="text-(--text-3) transition-transform" :class="expanded[run.machineId] ? 'rotate-90' : ''" />
          <span class="min-w-0 flex flex-col">
            <span class="min-w-0 flex items-center gap-2"><span class="font-semibold truncate" data-test="machine-name">{{ run.hostname ?? nameOf(run.machineId) }}</span><DeletedMachinePill v-if="run.machineDeleted" /></span>
            <!-- Non exécutée : motif réel du serveur (rattrapage échu, machine désactivée…), traduit ;
                 sans motif, la machine était hors ligne au lancement. -->
            <span v-if="run.status === 'offline'" class="text-small text-(--warn)" data-test="offline-reason">{{ run.failureReason ? translateReason(run.failureReason, t) : t('executions.live.offlineRow') }}</span>
            <span v-else-if="run.failureReason" class="text-small text-(--err) truncate">{{ translateReason(run.failureReason, t) }}</span>
          </span>
          <ExecutionStatusPill :status="run.status" :exit-code="run.exitCode" :waiting-reason="run.waitingReason" />
          <span class="font-mono text-ui text-(--text-2) max-sm:col-start-2" :class="exitCodeIsRed(run) ? 'text-(--err)!' : ''" data-test="exit-code">{{ run.exitCode === null ? '—' : t('executions.live.exitCode', { code: run.exitCode }) }}</span>
          <span class="font-mono text-ui text-(--text-2) text-right" data-test="duration">{{ duration(run.durationMs) }}</span>
        </button>
        <!-- Pas encore envoyé, ou jamais : pas de sortie à montrer, une ligne le dit (écart G). -->
        <p v-if="expanded[run.machineId] && (run.status === 'queued' || run.status === 'offline')" class="m-0 px-5 pb-4 pl-[52px] text-ui text-(--text-2)" data-test="no-output-yet">
          {{ run.status === 'queued' ? t('executions.live.notSentYet') : t('executions.live.notSent') }}
        </p>
        <div v-else-if="expanded[run.machineId]" class="px-5 pb-4">
          <div class="rounded-(--radius) overflow-hidden bg-(--term-bg) border border-(--border)">
            <div class="flex items-center gap-2.5 py-1.5 pl-4 pr-2.5 border-b border-(--term-border) text-(--term-text-2) text-ui">
              <RmmIcon name="terminal" :size="18" /><span>{{ t('executions.live.output') }}</span>
              <span v-if="run.outputTruncated" class="text-small text-(--term-warn)">{{ t('executions.live.truncated') }}</span>
              <span class="flex-1" />
              <button type="button" class="h-11 min-[960px]:h-[30px] px-2.5 rounded-(--radius-sm) bg-transparent text-(--term-text-2) text-small cursor-pointer hover:bg-(--term-surface)" @click="copy(run)">{{ t('executions.live.copy') }}</button>
            </div>
            <div class="max-h-[360px] overflow-y-auto px-5 py-3 font-mono text-ui leading-[1.65] text-(--term-text)" data-test="output">
              <span v-if="!run.output.length" class="text-(--term-text-3)">{{ isActive(run.status) ? t('executions.live.waitingOutput') : t('executions.live.noOutput') }}</span>
              <span v-for="(chunk, j) in run.output" :key="j" class="whitespace-pre-wrap" :class="chunk.stream === 'stderr' ? 'text-(--term-err)' : ''" :data-stream="chunk.stream">{{ chunk.data }}</span>
            </div>
          </div>
        </div>
      </div>
    </div>
    <!-- Suivi interrompu (#125, arbitrage du 9/12) : même modèle que les états d'erreur, à sa place sous la
         sortie déjà reçue, qui reste affichée au-dessus ; « Reprendre » relance le suivi. -->
    <ErrorState
      v-if="phase === 'error'"
      card
      compact
      :title="failure ?? t('executions.live.streamError')"
      :retry-label="failure === t('executions.live.notFound') ? t('common.retry') : t('executions.live.resume')"
      data-test="stream-error"
      @retry="start"
    />
  </section>
</template>
