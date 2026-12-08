<script setup lang="ts">
// Suivi d'une campagne de mise à jour de l'agent (mécanisme 7) : état (arrêtée ou expirée : la cause),
// réglages et échéance, décompte par état, puis **par machine** l'état, la version de départ et la version annoncée, et la
// cause d'un refus, d'un retour arrière ou d'un échec, telle que rapportée par l'agent. Annulation
// (les machines en attente sont closes ; celles en cours vont à leur terme). Pas de flux en direct : la
// page se rafraîchit toutes les quelques secondes tant que la campagne est en cours.
import type { Schemas } from '@rmm/api-client'

import { IN_FLIGHT, isRunningCampaign, UPDATE_TARGET_STATUSES } from '~/utils/agent-updates'
import { apiErrorKey } from '~/utils/api-errors'
import { translateReason } from '~/utils/deployment-events'
import { formatDateTime } from '~/utils/parc-format'

const POLL_MS = 5000

const { t, locale } = useI18n()
const api = useRmmClient()
const route = useRoute()
const toast = useToast()
const { can } = useRmmMe()

const id = computed(() => String(route.params.id ?? ''))
const campaign = ref<Schemas['CampaignDto'] | null>(null)
const targets = ref<Schemas['CampaignTargetDto'][]>([])
const state = ref<'pending' | 'success' | 'notFound' | 'error'>('pending')
const errorText = ref<string | null>(null)

useBreadcrumbs(['nav.packages', 'nav.agentUpdates'])
useHead({ title: () => campaign.value?.name ?? t('agentUpdates.detail.title') })

async function load() {
  try {
    const { data, error, response } = await api.GET('/agent-update-campaigns/{id}', { params: { path: { id: id.value } } })
    if (error || !data) {
      state.value = response?.status === 404 || response?.status === 400 ? 'notFound' : 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    campaign.value = data.campaign
    targets.value = data.targets
    state.value = 'success'
  } catch (e) {
    if (!campaign.value) state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}

let timer: ReturnType<typeof setInterval> | undefined
function schedulePolling() {
  clearInterval(timer)
  timer = undefined
  if (campaign.value && isRunningCampaign(campaign.value.status)) timer = setInterval(load, POLL_MS)
}
watch(() => campaign.value?.status, schedulePolling)
watch(id, load, { immediate: true })
onBeforeUnmount(() => clearInterval(timer))

const canCancel = computed(() => !!campaign.value && can('manage_machines') && isRunningCampaign(campaign.value.status))
const countOf = (status: Schemas['UpdateTargetStatusDto']): number => {
  const c = campaign.value?.counts
  if (!c) return 0
  if ((IN_FLIGHT as readonly string[]).includes(status)) return 0
  return (c as unknown as Record<string, number>)[status] ?? 0
}
// Décompte affiché : les machines en cours (envoi, téléchargement, essai, attente de l'utilisateur) sont regroupées.
const COUNT_KEYS = UPDATE_TARGET_STATUSES.filter((s) => !(IN_FLIGHT as readonly string[]).includes(s))
const targetDate = (tg: Schemas['CampaignTargetDto']) => tg.finished_at ?? tg.updated_at ?? tg.dispatched_at ?? null

const cancelOpen = ref(false)
const actionPending = ref(false)
const actionError = ref<string | null>(null)
async function cancel() {
  const c = campaign.value
  if (!c || actionPending.value) return
  actionPending.value = true
  actionError.value = null
  try {
    const { data, error } = await api.POST('/agent-update-campaigns/{id}/cancel', { params: { path: { id: c.id } } })
    if (error || !data) {
      actionError.value = t(apiErrorKey(error))
      return
    }
    cancelOpen.value = false
    campaign.value = data
    toast.add({ title: t('agentUpdates.cancel.done'), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await load()
  } catch (e) {
    actionError.value = t(apiErrorKey(e))
  } finally {
    actionPending.value = false
  }
}
function openCancel() {
  actionError.value = null
  cancelOpen.value = true
}

const cols = 'grid-cols-[minmax(160px,1.3fr)_110px_minmax(110px,0.8fr)_minmax(110px,0.8fr)_170px_150px]'
</script>

<template>
  <div class="flex flex-col gap-6">
    <BackButton to="/agent-updates" />

    <div v-if="state === 'notFound'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="not-found">{{ $t('agentUpdates.detail.notFound') }}</div>
    <div v-else-if="state === 'error'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="load-error">
      {{ $t('agentUpdates.loadError') }} <span class="text-(--text-3)">{{ errorText }}</span>
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <div v-else-if="!campaign" class="rmm-card px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <div class="flex items-start gap-4 flex-wrap">
        <span class="size-12 shrink-0 grid place-items-center rounded-(--radius) bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="update" :size="26" /></span>
        <div class="flex-1 min-w-[260px] flex flex-col gap-1.5">
          <div class="flex items-center gap-3 flex-wrap">
            <h1 class="rmm-h1" data-test="campaign-name">{{ campaign.name }}</h1>
            <CampaignStatusPill :status="campaign.status" data-test="campaign-status" />
          </div>
          <span class="text-ui text-(--text-2)">{{ $t('agentUpdates.detail.target') }} <span class="font-mono">{{ campaign.version }}</span></span>
        </div>
        <div class="flex gap-2.5 flex-wrap">
          <button v-if="canCancel" type="button" class="rmm-btn" data-test="cancel" @click="openCancel"><RmmIcon name="stop-circle" :size="18" />{{ $t('agentUpdates.cancel.action') }}</button>
        </div>
      </div>

      <div v-if="campaign.status === 'stopped'" class="flex items-center gap-3 px-4 py-3.5 rounded-(--radius) bg-(--err-soft) flex-wrap" data-test="stop-reason">
        <RmmIcon name="warning" :size="20" class="text-(--err)" />
        <span class="flex-1 min-w-[240px] text-ui">{{ $t('agentUpdates.detail.stopped', { reason: campaign.stop_reason ?? '' }) }}</span>
      </div>
      <div v-else-if="campaign.status === 'expired'" class="flex items-center gap-3 px-4 py-3.5 rounded-(--radius) bg-(--warn-soft) flex-wrap" data-test="expired-reason">
        <RmmIcon name="timer-off" :size="20" class="text-(--warn)" />
        <span class="flex-1 min-w-[240px] text-ui">{{ $t('agentUpdates.detail.expired', { reason: campaign.stop_reason ?? '' }) }}</span>
      </div>

      <div class="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-5 gap-3">
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.detail.created') }}</span>
          <span class="text-ui font-medium">{{ formatDateTime(campaign.created_at, locale) }}</span>
        </div>
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.form.batchSize') }}</span>
          <span class="text-ui font-medium font-mono">{{ campaign.batch_size }}</span>
        </div>
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.form.threshold') }}</span>
          <span class="text-ui font-medium font-mono">{{ $t('agentUpdates.detail.percent', { n: campaign.failure_threshold_percent }) }}</span>
        </div>
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.form.rollbackAfter') }}</span>
          <span class="text-ui font-medium font-mono">{{ $t('agentUpdates.detail.seconds', { n: campaign.rollback_after_secs }) }}</span>
        </div>
        <div class="rmm-card p-4 flex flex-col gap-1">
          <span class="text-small text-(--text-2)">{{ $t('agentUpdates.detail.deadline') }}</span>
          <span class="text-ui font-medium" data-test="deadline">{{ formatDateTime(campaign.deadline_at, locale) }}</span>
        </div>
      </div>

      <div class="flex gap-2 flex-wrap items-center" data-test="counts">
        <span v-show="campaign.counts.in_flight > 0" class="inline-flex items-center gap-1.5">
          <span class="rmm-pill bg-(--accent-soft) text-(--accent-strong)"><RmmIcon name="progress-activity" :size="14" class="animate-spin" />{{ $t('agentUpdates.detail.inFlight') }}</span><span class="font-mono text-ui" data-count="in_flight">{{ campaign.counts.in_flight }}</span>
        </span>
        <span v-for="k in COUNT_KEYS" v-show="countOf(k) > 0" :key="k" class="inline-flex items-center gap-1.5">
          <UpdateTargetStatusPill :status="k" /><span class="font-mono text-ui" :data-count="k">{{ countOf(k) }}</span>
        </span>
        <span class="text-ui text-(--text-2) ml-auto">{{ $t('agentUpdates.detail.total', { n: campaign.counts.total }) }}</span>
      </div>

      <section class="flex flex-col gap-3">
        <h2 class="rmm-h2">{{ $t('agentUpdates.detail.machines') }}</h2>
        <div class="rmm-card overflow-x-auto">
          <div class="min-w-[900px] rmm-list">
            <div class="rmm-list__head grid gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="cols">
              <span>{{ $t('agentUpdates.targets.machine') }}</span><span>{{ $t('agentUpdates.targets.os') }}</span><span>{{ $t('agentUpdates.targets.from') }}</span><span>{{ $t('agentUpdates.targets.current') }}</span><span>{{ $t('agentUpdates.targets.status') }}</span><span>{{ $t('agentUpdates.targets.date') }}</span>
            </div>
            <div v-if="!targets.length" class="px-5 py-10 text-center text-(--text-2)">{{ $t('agentUpdates.targets.empty') }}</div>
            <div v-for="tg in targets" :key="tg.machine_id" class="flex flex-col border-b border-(--border)" :data-target="tg.machine_id">
              <div class="rmm-list__row grid gap-4 items-center px-5 py-3 text-ui" :class="cols">
                <span v-if="tg.machine_deleted" class="min-w-0 flex items-center gap-2"><span class="font-medium truncate">{{ tg.hostname }}</span><DeletedMachinePill /></span>
                <NuxtLink v-else :to="`/devices/${tg.machine_id}`" class="font-medium truncate">{{ tg.hostname }}</NuxtLink>
                <span class="text-(--text-2)" :data-label="$t('agentUpdates.targets.os')">{{ tg.os_family ? $t(`agentUpdates.os.${tg.os_family}`) : '—' }}</span>
                <span class="font-mono text-(--text-2) truncate" :data-label="$t('agentUpdates.targets.from')">{{ tg.from_version ?? '—' }}</span>
                <span class="font-mono truncate" :data-label="$t('agentUpdates.targets.current')">{{ tg.current_version }}</span>
                <span :data-label="$t('agentUpdates.targets.status')"><UpdateTargetStatusPill :status="tg.status" /></span>
                <span class="text-(--text-2)" :data-label="$t('agentUpdates.targets.date')">{{ formatDateTime(targetDate(tg), locale) || '—' }}</span>
              </div>
              <span v-if="tg.status === 'awaiting_user'" class="px-5 pb-3 -mt-1 text-small text-(--text-2)" data-test="target-awaiting-user">{{ $t('agentUpdates.targetHelp.awaiting_user') }}</span>
              <span v-if="tg.reason" class="px-5 pb-3 -mt-1 text-small" :class="tg.status === 'rejected' || tg.status === 'rolled_back' || tg.status === 'failed' ? 'text-(--err)' : 'text-(--text-2)'" data-test="target-reason">{{ translateReason(tg.reason, t) }}</span>
            </div>
          </div>
        </div>
      </section>
    </template>

    <RmmModal
      v-model:open="cancelOpen"
      icon="stop-circle"
      danger
      width="500px"
      :title="$t('agentUpdates.cancel.title')"
      :description="$t('agentUpdates.cancel.description')"
      :primary-label="$t('agentUpdates.cancel.action')"
      :primary-disabled="actionPending"
      @primary="cancel"
    >
      <FormError :message="actionError" />
    </RmmModal>
  </div>
</template>
