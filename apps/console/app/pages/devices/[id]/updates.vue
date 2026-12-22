<script setup lang="ts">
// Onglet « Correctifs » du détail d'un appareil Windows (lot 5 critère 4) : correctifs en attente au
// dernier relevé, rafraîchissement (l'agent lance une recherche Windows Update qui peut durer plusieurs
// minutes : indicateur avec le temps écoulé), puis sélection et déclenchement de leur installation, qui
// devient un déploiement suivi comme les autres.
import type { Schemas } from '@rmm/api-client'

import { useDeviceContext } from '~/composables/useDeviceContext'
import { apiErrorKey } from '~/utils/api-errors'
import { formatBytes, formatDateTime } from '~/utils/parc-format'
import { deploymentLink, refreshErrorKey, windowsErrorCode } from '~/utils/packages'
import { classificationKey, isSecurityUpdate, SEVERITY_PILL, severityKey } from '~/utils/windows-updates'

const { t, locale } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { machine } = useDeviceContext()
const { can, status: meStatus } = useRmmMe()

const pending = ref<Schemas['PendingUpdatesDto'] | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)

async function load() {
  const m = machine.value
  if (!m) return
  try {
    const { data, error } = await api.GET('/machines/{id}/windows-updates', { params: { path: { id: m.id } } })
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    pending.value = data
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
watch(() => machine.value?.id, load, { immediate: true })

const updates = computed(() => pending.value?.updates ?? [])
// Dernier échec depuis le relevé (quotidien ou manuel, #346) : date et motif, à partir d'un code court.
const lastFailure = computed(() => {
  const at = pending.value?.last_failure_at
  if (!at) return null
  const code = pending.value?.last_failure_code ?? 'agent'
  const reason = code.startsWith('0x') ? t('updates.failureReason.windows', { code }) : t(code === 'timeout' ? 'updates.failureReason.timeout' : 'updates.failureReason.agent')
  return t('updates.lastFailure', { date: formatDateTime(at, locale.value), reason })
})
const canInstall = computed(() => can('install_patches'))

// Rafraîchissement : la requête reste ouverte pendant la recherche de l'agent (jusqu'à 5 minutes).
const refreshing = ref(false)
const elapsed = ref(0)
const refreshError = ref<string | null>(null)
let ticker: ReturnType<typeof setInterval> | undefined
let controller: AbortController | null = null

async function refresh() {
  const m = machine.value
  if (!m || refreshing.value) return
  refreshing.value = true
  refreshError.value = null
  elapsed.value = 0
  const started = Date.now()
  ticker = setInterval(() => {
    elapsed.value = Math.floor((Date.now() - started) / 1000)
  }, 1000)
  controller = new AbortController()
  try {
    const { data, error } = await api.POST('/machines/{id}/windows-updates/refresh', { params: { path: { id: m.id } }, signal: controller.signal })
    if (error || !data) {
      const code = windowsErrorCode(error)
      refreshError.value = code ? t('updates.errors.agentCode', { code }) : t(refreshErrorKey(error))
      return
    }
    pending.value = data
    state.value = 'success'
    selected.value = new Set([...selected.value].filter((id) => data.updates.some((u) => u.update_id === id)))
    toast.add({ title: t('updates.refreshed', { n: data.updates.length }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch (e) {
    if (!controller?.signal.aborted) refreshError.value = t(apiErrorKey(e))
  } finally {
    clearInterval(ticker)
    refreshing.value = false
    controller = null
  }
}
onBeforeUnmount(() => {
  clearInterval(ticker)
  controller?.abort()
})

const elapsedText = computed(() => {
  const m = Math.floor(elapsed.value / 60)
  const s = String(elapsed.value % 60).padStart(2, '0')
  return `${m}:${s}`
})

// Sélection et installation.
const selected = ref<Set<string>>(new Set())
const allSelected = computed(() => updates.value.length > 0 && updates.value.every((u) => selected.value.has(u.update_id)))
function toggle(id: string) {
  const next = new Set(selected.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selected.value = next
}
function toggleAll() {
  selected.value = allSelected.value ? new Set() : new Set(updates.value.map((u) => u.update_id))
}
// « Tout cocher : sécurité » (#202) : les correctifs de sécurité, quelle que soit la langue de Windows.
const securityIds = computed(() => updates.value.filter((u) => isSecurityUpdate(u.classification)).map((u) => u.update_id))
function selectSecurity() {
  selected.value = new Set(securityIds.value)
}
// Bouton « Installer » grisé faute de sélection : la raison se lit sous l'en-tête, avec le raccourci.
const installHint = computed(() => canInstall.value && updates.value.length > 0 && selected.value.size === 0 && !refreshing.value)

// Libellés traduits (#202) ; une valeur que la console ne connaît pas reste affichée telle quelle.
type Update = Schemas['PendingUpdatesDto']['updates'][number]
function classificationText(u: Update): string {
  const key = classificationKey(u.classification)
  return key ? t(`updates.classification.${key}`) : (u.classification ?? '—')
}
function severityPill(u: Update): { text: string; class: string } | null {
  const key = severityKey(u.severity)
  if (key) return { text: t(`updates.severity.${key}`), class: SEVERITY_PILL[key] }
  if (!u.severity || u.severity.trim().toLowerCase() === 'unspecified') return null
  return { text: u.severity, class: 'bg-(--neutral-soft) text-(--neutral)' }
}

const rebootSelected = computed(() => updates.value.some((u) => selected.value.has(u.update_id) && u.reboot_required))

const installOpen = ref(false)
const installPending = ref(false)
const installError = ref<string | null>(null)
async function install() {
  const m = machine.value
  if (!m || !selected.value.size || installPending.value) return
  installPending.value = true
  installError.value = null
  try {
    const { data, error } = await api.POST('/windows-update-deployments', {
      body: { name: t('updates.deploymentName', { host: m.hostname, n: selected.value.size }), machine_ids: [m.id], update_ids: [...selected.value] },
    })
    if (error || !data) {
      installError.value = t(apiErrorKey(error))
      return
    }
    installOpen.value = false
    toast.add({ title: t('updates.installStarted', { n: selected.value.size }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await navigateTo(`/deployments/${data.id}`)
  } catch (e) {
    installError.value = t(apiErrorKey(e))
  } finally {
    installPending.value = false
  }
}

// Classification : « Mises à jour de sécurité » tient entière dans sa pastille (#202).
const cols = 'grid-cols-[28px_minmax(260px,2fr)_120px_minmax(190px,1fr)_90px_minmax(140px,1fr)]'
</script>

<template>
  <div class="flex flex-col gap-4">
    <div v-if="machine && machine.os_family !== 'windows'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="not-windows">{{ $t('updates.windowsOnly') }}</div>
    <template v-else>
      <div class="flex items-center gap-3 flex-wrap">
        <div class="flex-1 min-w-[240px] flex flex-col gap-0.5">
          <h2 class="rmm-h2">{{ $t('updates.title') }}</h2>
          <span v-if="updates.length" class="rmm-pill self-start bg-(--warn-soft) text-(--warn)" data-test="pending-updates-status"><RmmIcon name="warning" :size="14" />{{ $t('updates.pendingStatus', { n: updates.length }, updates.length) }}</span>
          <span class="text-ui text-(--text-2)" data-test="collected">{{ pending?.collected_at ? $t('updates.collectedAt', { date: formatDateTime(pending.collected_at, locale) }) : $t(lastFailure ? 'updates.neverSucceeded' : 'updates.neverCollected') }}</span>
          <span v-if="lastFailure" class="text-ui text-(--warn)" data-test="last-failure">{{ lastFailure }}</span>
        </div>
        <template v-if="canInstall">
          <NuxtLink v-if="machine" :to="deploymentLink([machine.id], { kind: 'windows_updates' })" class="rmm-btn no-underline hover:no-underline" data-test="plan-updates">
            <RmmIcon name="schedule" :size="18" />{{ $t('updates.plan') }}
          </NuxtLink>
          <button type="button" class="rmm-btn" :disabled="refreshing" data-test="refresh" @click="refresh">
            <RmmIcon name="restart-alt" :size="18" :class="refreshing ? 'animate-spin' : ''" />{{ $t('updates.refresh') }}
          </button>
          <button
            type="button"
            class="rmm-btn rmm-btn--primary"
            :disabled="!selected.size || refreshing"
            :title="installHint ? $t('updates.installHint') : undefined"
            :aria-describedby="installHint ? 'updates-install-hint' : undefined"
            data-test="install"
            @click="installOpen = true; installError = null"
          >
            <RmmIcon name="download" :size="18" />{{ $t('updates.install', { n: selected.size }) }}
          </button>
        </template>
      </div>

      <div v-if="installHint" class="flex items-center gap-x-3 gap-y-2 flex-wrap px-3.5 py-2.5 rounded-(--radius-sm) bg-(--surface-2) text-ui text-(--text-2)" data-test="install-hint">
        <RmmIcon name="info" :size="18" class="shrink-0" />
        <span id="updates-install-hint" class="flex-1 min-w-[180px]">{{ $t('updates.installHint') }}</span>
        <button v-if="securityIds.length" type="button" class="rmm-btn h-8!" data-test="select-security" @click="selectSecurity">
          <RmmIcon name="shield" :size="18" />{{ $t('updates.selectSecurity', { n: securityIds.length }) }}
        </button>
      </div>

      <div v-if="refreshing" class="flex items-center gap-3 px-4 py-3.5 rounded-(--radius) bg-(--accent-soft) text-ui" role="status" aria-live="polite" data-test="refreshing">
        <RmmIcon name="progress-activity" :size="20" class="text-(--accent-strong) animate-spin" />
        <span class="flex-1">{{ $t('updates.refreshing') }}</span>
        <span class="font-mono text-(--text-2)" data-test="elapsed">{{ elapsedText }}</span>
      </div>
      <FormError :message="refreshError" />
      <div v-if="machine?.status === 'offline' && canInstall" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" role="note">
        <RmmIcon name="cloud-off" :size="18" class="text-(--warn)" />
        <span>{{ $t('updates.offlineHint') }}</span>
      </div>

      <div v-if="meStatus === 'success' && !can('view_machines')" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('parc.forbidden') }}</div>
      <div v-else class="rmm-card overflow-x-auto">
        <div class="min-w-[920px] rmm-list">
          <div class="rmm-list__head grid gap-4 items-center px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)" :class="[cols, canInstall && updates.length ? 'rmm-list__head--tools' : '']">
            <span class="rmm-list__keep"><RmmCheckbox v-if="canInstall && updates.length" :checked="allSelected" :indeterminate="selected.size > 0 && !allSelected" :label="$t('updates.selectAll')" @toggle="toggleAll" /></span>
            <span>{{ $t('updates.columns.title') }}</span><span>{{ $t('updates.columns.kb') }}</span><span>{{ $t('updates.columns.classification') }}</span><span>{{ $t('updates.columns.size') }}</span><span>{{ $t('updates.columns.flags') }}</span>
          </div>
          <ErrorState v-if="state === 'error'" :title="$t('updates.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
          <div v-else-if="state === 'pending'" class="px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
          <div v-else-if="!updates.length" class="px-5 py-16 text-center text-(--text-2)" data-test="empty">{{ pending?.collected_at ? $t('updates.empty') : $t('updates.emptyNever') }}</div>
          <div v-for="u in updates" :key="u.update_id" class="rmm-list__row grid gap-4 items-center px-5 py-3 border-b border-(--border) text-ui" :class="cols" :data-update="u.update_id">
            <span class="rmm-list__inline"><RmmCheckbox v-if="canInstall" :checked="selected.has(u.update_id)" :label="$t('updates.selectOne', { title: u.title })" @toggle="toggle(u.update_id)" /></span>
            <span class="min-w-0 flex flex-col">
              <span class="font-medium">{{ u.title }}</span>
              <span v-if="severityPill(u)" class="rmm-pill self-start mt-1 h-[22px]!" :class="severityPill(u)?.class" :title="$t('updates.severity.label')" data-test="severity">{{ severityPill(u)?.text }}</span>
            </span>
            <span class="font-mono text-(--text-2)" :data-label="$t('updates.columns.kb')">{{ u.kb_article_ids.map((kb) => `KB${kb}`).join(', ') || '—' }}</span>
            <span class="min-w-0" :data-label="$t('updates.columns.classification')">
              <span v-if="u.classification" class="rmm-pill max-w-full bg-(--surface-2) text-(--text-2)" :title="classificationText(u)" data-test="classification"><span class="truncate">{{ classificationText(u) }}</span></span>
              <span v-else class="text-(--text-2)">—</span>
            </span>
            <span class="font-mono text-(--text-2)" :data-label="$t('updates.columns.size')">{{ u.size_bytes != null ? formatBytes(u.size_bytes, locale) : '—' }}</span>
            <span class="flex gap-1.5 flex-wrap" :data-label="$t('updates.columns.flags')">
              <span v-if="u.reboot_required" class="rmm-pill bg-(--warn-soft) text-(--warn)">{{ $t('updates.reboot') }}</span>
              <span v-if="u.is_downloaded" class="rmm-pill bg-(--surface-2) text-(--text-2)">{{ $t('updates.downloaded') }}</span>
            </span>
          </div>
        </div>
      </div>
    </template>

    <RmmModal
      v-model:open="installOpen"
      icon="download"
      width="520px"
      :title="$t('updates.installTitle', { n: selected.size })"
      :description="$t('updates.installDescription', { host: machine?.hostname ?? '' })"
      :primary-label="$t('updates.installConfirm')"
      :primary-disabled="installPending"
      @primary="install"
    >
      <div v-if="rebootSelected" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" role="note" data-test="reboot-note">
        <RmmIcon name="warning" :size="18" class="text-(--warn)" />
        <span>{{ $t('updates.rebootNote') }}</span>
      </div>
      <FormError :message="installError" />
    </RmmModal>
  </div>
</template>
