<script setup lang="ts">
// Suivi d'un déploiement : décompte par état, puis **par machine** l'état, le code de retour, la date et
// la fin du journal de l'installeur (lot 5 critère 1) ; journal d'exécution du planificateur ; relance
// (critère 2 : seules les machines en échec ou hors ligne repartent, celles déjà traitées ne sont pas
// réinstallées) et annulation. Pas de flux en direct pour les déploiements : la page se rafraîchit
// toutes les quelques secondes tant que le déploiement est actif.
import type { Schemas } from '@rmm/api-client'

import { apiErrorCode, apiErrorKey } from '~/utils/api-errors'
import { describeDeploymentEvent, translateReason } from '~/utils/deployment-events'
import { exitCodeIsError } from '~/utils/exit-code'
import { formatDateTime } from '~/utils/parc-format'
import { deploymentCapability, formatInZone, isActiveDeployment, retryableCount, retryErrorKey, succeededCount, TARGET_STAGES, windowDeleted } from '~/utils/packages'

const POLL_MS = 5000
const TARGET_PAGE = 200
const MAX_TARGET_PAGES = 10

const { t, locale } = useI18n()
const api = useRmmClient()
const route = useRoute()
const toast = useToast()
const { can, canStop } = useRmmMe()

const id = computed(() => String(route.params.id ?? ''))
const deployment = ref<Schemas['DeploymentDto'] | null>(null)
const targets = ref<Schemas['DeploymentTargetDto'][]>([])
const events = ref<Schemas['DeploymentEventDto'][]>([])
const windowInfo = ref<Schemas['MaintenanceWindowDto'] | null>(null)
const state = ref<'pending' | 'success' | 'notFound' | 'error'>('pending')
const errorText = ref<string | null>(null)

useBreadcrumbs(['nav.packages', 'packages.tabs.deployments'])
useHead({ title: () => deployment.value?.name ?? t('deployments.detail.title') })

async function loadTargets() {
  const all: Schemas['DeploymentTargetDto'][] = []
  let offset: number | null = 0
  for (let page = 0; page < MAX_TARGET_PAGES && offset !== null; page++) {
    const from: number = offset
    const { data } = await api.GET('/deployments/{id}/targets', { params: { path: { id: id.value }, query: { limit: TARGET_PAGE, offset: from } } })
    if (!data) break
    all.push(...data.items)
    offset = data.next_offset ?? null
  }
  targets.value = all
}

async function loadEvents() {
  const { data } = await api.GET('/deployments/{id}/events', { params: { path: { id: id.value }, query: { limit: 200 } } })
  events.value = data?.items ?? []
}

async function load() {
  try {
    const { data, error, response } = await api.GET('/deployments/{id}', { params: { path: { id: id.value } } })
    if (error || !data) {
      state.value = response?.status === 404 || response?.status === 400 ? 'notFound' : 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    deployment.value = data
    state.value = 'success'
    await Promise.all([loadTargets(), loadEvents(), loadWindow(data.maintenance_window_id ?? null)])
  } catch (e) {
    if (!deployment.value) state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}

async function loadWindow(windowId: string | null) {
  if (!windowId || windowInfo.value?.id === windowId) return
  try {
    const { data } = await api.GET('/maintenance-windows/{id}', { params: { path: { id: windowId } } })
    windowInfo.value = data ?? null
  } catch {
    windowInfo.value = null
  }
}

let timer: ReturnType<typeof setInterval> | undefined
function schedulePolling() {
  clearInterval(timer)
  timer = undefined
  if (isMoving.value) timer = setInterval(load, POLL_MS)
}
// Annulé, un déploiement bouge encore tant qu'un appareil n'a pas dit si son installation est arrêtée.
const isMoving = computed(() => !!deployment.value && (isActiveDeployment(deployment.value.status) || deployment.value.counts.running > 0))
watch(isMoving, schedulePolling)
watch(id, load, { immediate: true })
onBeforeUnmount(() => clearInterval(timer))

const hostnames = computed(() => new Map(targets.value.map((tg) => [tg.machine_id, tg.hostname])))
const canPilot = computed(() => !!deployment.value && can(deploymentCapability(deployment.value.kind)))
const retryable = computed(() => (deployment.value ? retryableCount(deployment.value.counts) : 0))
const done = computed(() => (deployment.value ? succeededCount(deployment.value.counts) : 0))
// Fenêtre de maintenance supprimée : le serveur refuse la relance (409), la console ne la propose pas.
const isWindowDeleted = computed(() => windowDeleted(events.value))
const canRetry = computed(() => canPilot.value && deployment.value?.status !== 'cancelled' && !isWindowDeleted.value && retryable.value > 0)
// Annuler reste permis fonctionnalité coupée (ADR 0026, #311) ; relancer, non.
const canCancel = computed(() => !!deployment.value && canStop(deploymentCapability(deployment.value.kind)) && isActiveDeployment(deployment.value.status))

const what = computed(() => {
  const d = deployment.value
  if (!d) return ''
  if (d.kind === 'windows_updates') return d.update_ids.length ? t('deployments.updatesNamed', { n: d.update_ids.length }) : t('deployments.updatesAll')
  return d.package ? `${d.package.name} ${d.package.version}` : '—'
})

const COUNT_KEYS = ['succeeded', 'succeeded_reboot_required', 'running', 'pending', 'failed', 'offline', 'cancelled', 'not_applicable'] as const

// Journal de l'installeur, déplié par machine.
const expanded = ref<Set<string>>(new Set())
function toggle(machineId: string) {
  const next = new Set(expanded.value)
  if (next.has(machineId)) next.delete(machineId)
  else next.add(machineId)
  expanded.value = next
}

// Journal traduit par code (utils/deployment-events.ts) : jamais de code ni de clé brute à l'écran.
const journal = computed(() => events.value.map((e) => ({ ...e, ...describeDeploymentEvent(e, t) })))
const stageText = (stage: string | null | undefined) => (stage && (TARGET_STAGES as readonly string[]).includes(stage) ? t(`deployments.stages.${stage}`) : (stage ?? ''))
const STOP_KINDS = ['stop_requested', 'stop_unsupported', 'stop_too_late']
/** Étape en cours ou, déploiement annulé pendant l'installation, ce que devient cet appareil. */
const progressText = (tg: Schemas['DeploymentTargetDto']) => (tg.stop && STOP_KINDS.includes(tg.stop) ? t(`deployments.events.${tg.stop}`) : stageText(tg.stage))
const targetDate = (tg: Schemas['DeploymentTargetDto']) => tg.finished_at ?? tg.started_at ?? tg.dispatched_at ?? null

// Actions.
const retryOpen = ref(false)
const cancelOpen = ref(false)
const actionPending = ref(false)
const actionError = ref<string | null>(null)

async function retry() {
  const d = deployment.value
  if (!d || actionPending.value) return
  actionPending.value = true
  actionError.value = null
  try {
    const { data, error } = await api.POST('/deployments/{id}/retry', { params: { path: { id: d.id } } })
    if (error || !data) {
      // La fenêtre a pu être supprimée depuis le dernier chargement : le journal le dira.
      if (apiErrorCode(error) === 'conflict') await loadEvents()
      actionError.value = t(retryErrorKey(error, { status: d.status, windowDeleted: isWindowDeleted.value }))
      return
    }
    retryOpen.value = false
    deployment.value = data.deployment
    toast.add({ title: t('deployments.retry.done', { n: data.retried }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await load()
  } catch (e) {
    actionError.value = t(apiErrorKey(e))
  } finally {
    actionPending.value = false
  }
}

async function cancel() {
  const d = deployment.value
  if (!d || actionPending.value) return
  actionPending.value = true
  actionError.value = null
  try {
    const { data, error } = await api.POST('/deployments/{id}/cancel', { params: { path: { id: d.id } } })
    if (error || !data) {
      actionError.value = t(apiErrorKey(error))
      return
    }
    cancelOpen.value = false
    deployment.value = data
    toast.add({ title: t('deployments.cancel.done'), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await load()
  } catch (e) {
    actionError.value = t(apiErrorKey(e))
  } finally {
    actionPending.value = false
  }
}
function openAction(which: 'retry' | 'cancel') {
  actionError.value = null
  if (which === 'retry') retryOpen.value = true
  else cancelOpen.value = true
}

const cols = 'grid-cols-[minmax(160px,1.3fr)_200px_90px_minmax(150px,1fr)_80px_minmax(120px,1fr)_24px]'
</script>

<template>
  <div class="flex flex-col gap-6">
    <BackButton to="/deployments" />

    <div v-if="state === 'notFound'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="not-found">{{ $t('deployments.detail.notFound') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('deployments.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
    <div v-else-if="!deployment" class="rmm-card px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <div class="flex items-start gap-4 flex-wrap">
        <span class="size-12 shrink-0 grid place-items-center rounded-(--radius) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon :name="deployment.kind === 'package' ? 'deployed-code' : 'update'" :size="26" /></span>
        <div class="flex-1 min-w-[260px] flex flex-col gap-1.5">
          <div class="flex items-center gap-3 flex-wrap">
            <h1 class="rmm-h1" data-test="deployment-name">{{ deployment.name }}</h1>
            <DeploymentStatusPill :status="deployment.status" data-test="deployment-status" />
          </div>
          <span class="text-ui text-(--text-2)">{{ $t(`deployments.kinds.${deployment.kind}`) }} · <span class="font-mono">{{ what }}</span></span>
        </div>
        <div class="flex gap-2.5 flex-wrap">
          <button v-if="canCancel" type="button" class="rmm-btn" data-test="cancel" @click="openAction('cancel')"><RmmIcon name="stop-circle" :size="18" />{{ $t('deployments.cancel.action') }}</button>
        </div>
      </div>

      <div v-if="canRetry" class="flex items-center gap-3 px-4 py-3.5 rounded-(--radius) bg-(--warn-soft) flex-wrap" data-test="retry-bar">
        <RmmIcon name="restart-alt" :size="20" class="text-(--warn)" />
        <span class="flex-1 min-w-[240px] text-ui" data-test="retry-explain">{{ $t('deployments.retry.explain', { n: retryable, done }) }}</span>
        <button type="button" class="rmm-btn rmm-btn--primary" data-test="retry" @click="openAction('retry')">{{ $t('deployments.retry.action', { n: retryable }) }}</button>
      </div>

      <div class="grid grid-cols-2 md:grid-cols-4 gap-3">
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('deployments.detail.start') }}</span>
          <span class="text-ui font-medium">{{ formatDateTime(deployment.start_at, locale) }}</span>
        </div>
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('deployments.detail.window') }}</span>
          <span class="text-ui font-medium" data-test="deployment-window">{{ windowInfo ? `${windowInfo.name} · ${windowInfo.timezone}` : isWindowDeleted ? $t('deployments.detail.windowDeleted') : $t('deployments.form.noWindow') }}</span>
          <span v-if="windowInfo?.next_opening_at && deployment.status === 'scheduled'" class="text-small text-(--text-3)">{{ $t('deployments.detail.nextOpening', { date: formatInZone(windowInfo.next_opening_at, windowInfo.timezone, locale) }) }}</span>
        </div>
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('deployments.form.concurrency') }}</span>
          <span class="text-ui font-medium font-mono">{{ deployment.max_concurrency }}</span>
        </div>
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('deployments.form.attempts') }}</span>
          <span class="text-ui font-medium font-mono">{{ deployment.max_attempts }}</span>
        </div>
      </div>
      <div v-if="deployment.package?.sha256" class="text-small text-(--text-2) flex gap-2 flex-wrap">
        {{ $t('packages.upload.sha256') }}<span class="font-mono break-all">{{ deployment.package.sha256 }}</span>
      </div>

      <div class="flex gap-2 flex-wrap" data-test="counts">
        <span v-for="k in COUNT_KEYS" v-show="deployment.counts[k] > 0" :key="k" class="inline-flex items-center gap-1.5">
          <TargetStatusPill :status="k" /><span class="font-mono text-ui" :data-count="k">{{ deployment.counts[k] }}</span>
        </span>
        <span class="text-ui text-(--text-2) ml-auto">{{ $t('deployments.detail.total', { n: deployment.counts.total }) }}</span>
      </div>

      <section class="flex flex-col gap-3">
        <h2 class="rmm-h2">{{ $t('deployments.detail.machines') }}</h2>
        <div class="rmm-card overflow-x-auto">
          <div class="min-w-[920px] rmm-list">
            <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
              <span>{{ $t('deployments.targets.machine') }}</span><span>{{ $t('deployments.targets.status') }}</span><span>{{ $t('deployments.targets.exitCode') }}</span><span>{{ $t('deployments.targets.date') }}</span><span>{{ $t('deployments.targets.attempts') }}</span><span>{{ $t('deployments.targets.stage') }}</span><span />
            </div>
            <div v-if="!targets.length" class="px-5 py-10 text-center text-(--text-2)">{{ $t('deployments.targets.empty') }}</div>
            <template v-for="tg in targets" :key="tg.machine_id">
              <button type="button" class="rmm-list__row w-full grid gap-4 items-center px-5 py-3 border-b border-(--border) bg-transparent text-left text-ui cursor-pointer hover:bg-(--surface-2)" :class="cols" :aria-expanded="expanded.has(tg.machine_id)" :data-target="tg.machine_id" @click="toggle(tg.machine_id)">
                <span class="min-w-0 flex items-center gap-2"><span class="rmm-list__title font-medium truncate">{{ tg.hostname }}</span><DeletedMachinePill v-if="tg.machine_deleted" /></span>
                <span :data-label="$t('deployments.targets.status')"><TargetStatusPill :status="tg.status" /></span>
                <span class="font-mono" :class="exitCodeIsError(tg.exit_code, tg.status === 'failed') && tg.exit_code !== null && tg.exit_code !== undefined ? 'text-(--err)' : ''" :data-label="$t('deployments.targets.exitCode')" data-test="exit-code">{{ tg.exit_code ?? '—' }}</span>
                <span class="text-(--text-2)" :data-label="$t('deployments.targets.date')" data-test="target-date">{{ formatDateTime(targetDate(tg), locale) || '—' }}</span>
                <span class="font-mono" :data-label="$t('deployments.targets.attempts')">{{ tg.attempts }}/{{ deployment.max_attempts }}</span>
                <span class="text-(--text-2) truncate" :data-label="$t('deployments.targets.stage')">{{ progressText(tg) }}</span>
                <RmmIcon :name="expanded.has(tg.machine_id) ? 'expand-less' : 'expand-more'" :size="18" class="rmm-list__corner text-(--text-3)" />
              </button>
              <div v-if="expanded.has(tg.machine_id)" class="px-5 py-3 border-b border-(--border) bg-(--surface-2) flex flex-col gap-2" data-test="target-log">
                <span v-if="tg.failure_reason" class="text-ui" :class="tg.status === 'not_applicable' ? 'text-(--text-2)' : 'text-(--err)'">{{ translateReason(tg.failure_reason, t) }}</span>
                <span class="text-small text-(--text-2)">{{ $t('deployments.targets.logTail') }}</span>
                <pre class="m-0 p-3 rounded-(--radius-sm) bg-(--term-bg) text-(--term-text) font-mono text-small whitespace-pre-wrap break-all max-h-[280px] overflow-y-auto">{{ tg.log_tail || $t('deployments.targets.noLog') }}</pre>
              </div>
            </template>
          </div>
        </div>
      </section>

      <section class="flex flex-col gap-3">
        <h2 class="rmm-h2">{{ $t('deployments.detail.journal') }}</h2>
        <div class="rmm-card flex flex-col" data-test="journal">
          <div v-if="!events.length" class="px-5 py-8 text-center text-(--text-2)">{{ $t('deployments.detail.journalEmpty') }}</div>
          <div v-for="(e, i) in journal" :key="e.id" class="rmm-list__row flex items-start gap-3 px-5 py-2.5 text-ui" :class="i ? 'border-t border-(--border)' : ''" :data-event="e.kind">
            <span class="w-[150px] shrink-0 text-(--text-2)">{{ formatDateTime(e.occurred_at, locale) }}</span>
            <span class="w-[170px] shrink-0 font-medium" data-test="event-label">{{ e.label }}</span>
            <span v-if="e.machine_id" class="w-[140px] shrink-0 font-mono truncate">{{ hostnames.get(e.machine_id) ?? e.machine_id.slice(0, 8) }}</span>
            <span class="flex-1 min-w-0 text-(--text-2) break-words" data-test="event-text">{{ e.text }}</span>
          </div>
        </div>
      </section>
    </template>

    <RmmModal
      v-model:open="retryOpen"
      icon="restart-alt"
      width="520px"
      :title="$t('deployments.retry.title')"
      :description="$t('deployments.retry.explain', { n: retryable, done })"
      :primary-label="$t('deployments.retry.action', { n: retryable })"
      :primary-disabled="actionPending"
      @primary="retry"
    >
      <FormError :message="actionError" />
    </RmmModal>

    <RmmModal
      v-model:open="cancelOpen"
      icon="stop-circle"
      danger
      width="500px"
      :title="$t('deployments.cancel.title')"
      :description="$t('deployments.cancel.description')"
      :primary-label="$t('deployments.cancel.action')"
      :primary-disabled="actionPending"
      @primary="cancel"
    >
      <FormError :message="actionError" />
    </RmmModal>
  </div>
</template>
