<script setup lang="ts">
// Écran de validation d'une demande d'action d'un agent IA (MCP v2, spec 2026-11-30-mcp-v2-actions §4.6).
// C'est le lien que l'agent donne (`/ai-actions/<id>?org=<organisation>`).
//
// L'écran MONTRE, il ne résume pas (§2, anti-objectifs) : application cliente et personne pour qui elle
// agit ; justification de l'agent, encadrée et étiquetée comme texte écrit par l'agent ; appareils (nom,
// système, en ligne ou non ; repliés au-delà de 20 mais dépliables) ; interpréteur ; contexte d'exécution
// en évidence ; délai ; texte INTÉGRAL du script, numéroté, avec son empreinte ; script de bibliothèque
// d'origine ; temps restant. Puis « Valider et exécuter » ou « Refuser » (motif facultatif).
//
// - Seule la personne pour qui l'agent agit (`mine`) tranche ; les autres membres lisent, avec
//   l'explication. rmm-server revérifie tout (personne, rôle, réglage, appareils, âge de la connexion).
// - Connexion de plus de 15 minutes : rmm-server répond `reauth_required`. Double authentification
//   active : une boîte demande le code TOTP (« mode sudo », la session est reconfirmée sans reconnexion),
//   puis la validation repart. Sinon, ou en repli dans la boîte : se reconnecter (déconnexion,
//   connexion, retour ici, `?org=` compris).
// - `?org=` différent de l'organisation active : bascule si la personne en est membre, sinon
//   « introuvable » expliqué. Jamais d'erreur muette.
// - Aucun appareil en ligne : « Valider » désactivé ; certains hors ligne : avertissement.
// - Session de dépannage visuel (spec §10) : validée par la capacité « prise en main » ; une fois
//   ouverte, la visionneuse existante (`DesktopView`) rejoint la MÊME session du relais que l'agent
//   dès l'affichage, sans clic (la personne voit ce qu'il fait et peut reprendre la souris), et « Arrêter la session de l'agent » la coupe
//   (`POST /ai-actions/{id}/stop`).
import type { Schemas } from '@rmm/api-client'

import { getRmmApiToken } from '~/composables/useRmmApi'
import { apiBaseUrl } from '~/utils/rmm-client'

import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'
import { formatDateTime } from '~/utils/parc-format'
import { errorCode } from '~/utils/rmm-client'
import { userDocPath } from '~/utils/user-docs'

type AiAction = Schemas['AiActionDto']

/** Appareils montrés avant de replier la liste (dépliable). */
const MACHINES_FOLDED = 20
/** Refus de validation après lesquels la demande a changé d'état côté serveur : on la relit. */
const RELOAD_ON = new Set(['already_decided', 'expired', 'ai_actions_disabled', 'ai_desktop_disabled', 'machines_changed', 'open_failed'])

const { t, te, locale } = useI18n()
const route = useRoute()
const api = useRmmClient()
const toast = useToast()
const { user, activeOrganizationId, switchOrganization } = useConsole()
const { can, status: meStatus } = useRmmMe()
const labels = useAiActionLabels()
const pendingCounter = usePendingAiActions()

useBreadcrumbs(['nav.aiActions', 'aiActions.detail.crumb'])
useHead({ title: () => t('aiActions.detail.title') })

const id = computed(() => String(route.params.id))
const action = ref<AiAction | null>(null)
const state = ref<'pending' | 'ready' | 'notFound' | 'notMember' | 'orgError' | 'error'>('pending')
const scriptName = ref<string | null>(null)

/**
 * Organisation de la demande (`?org=`) : si ce n'est pas l'active, bascule quand la personne en est
 * membre (le jeton de la console ne porte qu'une organisation), sinon `notMember`.
 */
async function ensureOrganization(): Promise<boolean> {
  const raw = route.query.org
  const wanted = typeof raw === 'string' && raw ? raw : null
  if (!wanted || wanted === activeOrganizationId.value) return true
  // Lien ouvert dans un nouvel onglet : la session n'est pas encore lue par la coque. L'organisation
  // active est relue ici, pour ne pas basculer vers celle qui l'est déjà.
  if (!activeOrganizationId.value) {
    const { data: session } = await authClient.getSession()
    if ((session?.session as { activeOrganizationId?: string | null } | undefined)?.activeOrganizationId === wanted) return true
  }
  const { data, error } = await authClient.organization.list()
  if (error || !data) {
    state.value = 'orgError'
    return false
  }
  const org = data.find((o) => o.id === wanted)
  if (!org) {
    state.value = 'notMember'
    return false
  }
  await switchOrganization(wanted)
  toast.add({ title: t('org.switched', { name: org.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  return true
}

async function fetchAction(): Promise<void> {
  const { data, error } = await api.GET('/ai-actions/{id}', { params: { path: { id: id.value } } })
  if (error || !data) {
    state.value = errorCode(error) === 'not_found' ? 'notFound' : 'error'
    return
  }
  action.value = data
  state.value = 'ready'
}

async function loadScriptName(scriptId: string | null | undefined) {
  scriptName.value = null
  if (!scriptId) return
  try {
    const { data } = await api.GET('/scripts/{id}', { params: { path: { id: scriptId } } })
    scriptName.value = data?.name ?? null
  } catch {
    // Script supprimé ou illisible : son identifiant est affiché à la place.
    scriptName.value = null
  }
}

async function load() {
  state.value = 'pending'
  action.value = null
  try {
    if (!(await ensureOrganization())) return
    await Promise.all([fetchAction(), labels.load()])
    // Relu après les `await` : TypeScript garde le `null` posé plus haut, d'où la conversion.
    const loaded = action.value as { script_id?: string | null } | null
    if (loaded) void loadScriptName(loaded.script_id)
  } catch {
    state.value = 'error'
  }
}
void load()
watch(id, () => void load())

// Temps restant avant expiration, à la seconde.
const now = ref(Date.now())
let ticker: ReturnType<typeof setInterval> | undefined
onMounted(() => {
  ticker = setInterval(() => {
    now.value = Date.now()
  }, 1000)
})
onBeforeUnmount(() => clearInterval(ticker))

const remainingSeconds = computed(() => (action.value ? Math.max(0, Math.floor((new Date(action.value.expires_at).getTime() - now.value) / 1000)) : 0))
const remainingText = computed(() => {
  const s = remainingSeconds.value
  return t('executions.live.minutes', { m: Math.floor(s / 60), s: s % 60 })
})

const machines = computed(() => action.value?.machines ?? [])
const machinesExpanded = ref(false)
const shownMachines = computed(() => (machinesExpanded.value ? machines.value : machines.value.slice(0, MACHINES_FOLDED)))
const onlineCount = computed(() => machines.value.filter((m) => m.available && m.status === 'online').length)
const offlineCount = computed(() => machines.value.length - onlineCount.value)

const isPending = computed(() => action.value?.status === 'pending' && remainingSeconds.value > 0)
const isDesktop = computed(() => action.value?.kind === 'desktop_session')
const canRun = computed(
  () => meStatus.value === 'success' && can('run_commands') && (!isDesktop.value || can('remote_control')),
)
/** La personne connectée peut trancher : c'est sa demande, son rôle le permet, elle est en attente. */
const canDecide = computed(() => !!action.value?.mine && canRun.value && isPending.value)

const busy = ref<'approve' | 'refuse' | null>(null)
const decisionError = ref<string | null>(null)
const reauth = ref(false)
const refusing = ref(false)
const note = ref('')

function errorText(code: string | undefined): string {
  return t(code && te(`aiActions.errors.${code}`) ? `aiActions.errors.${code}` : 'aiActions.errors.generic')
}

async function reloadAction() {
  try {
    await fetchAction()
  } catch {
    state.value = 'error'
  }
}

async function approve() {
  if (!canDecide.value || onlineCount.value === 0 || busy.value) return
  busy.value = 'approve'
  decisionError.value = null
  reauth.value = false
  try {
    const { data, error } = await api.POST('/ai-actions/{id}/approve', { params: { path: { id: id.value } } })
    if (data) {
      action.value = data
      toast.add({ title: t('aiActions.detail.approvedToast'), icon: 'i-material-symbols-check-circle-outline-rounded' })
      void pendingCounter.refresh()
      return
    }
    const code = errorCode(error)
    if (code === 'reauth_required') {
      if (twoFactorEnabled.value) openStepUp()
      else reauth.value = true
      return
    }
    decisionError.value = errorText(code)
    if (code && RELOAD_ON.has(code)) {
      await reloadAction()
      void pendingCounter.refresh()
    }
  } catch {
    decisionError.value = errorText(undefined)
  } finally {
    busy.value = null
  }
}

// ---------------------------------------------------------------- session de dépannage visuel

type Machine = Schemas['MachineDto']
const desktopMachine = ref<Machine | null>(null)
const apiBase = apiBaseUrl(String(useRuntimeConfig().public.rmmApiBase ?? ''), window.location.origin)
const sessionOpen = computed(() => !!action.value?.session_open)
const stopping = ref(false)

/** Appareil de la session ouverte, pour la visionneuse (lu une fois la session ouverte). */
async function loadDesktopMachine() {
  const machineId = action.value?.machines[0]?.id
  if (!sessionOpen.value || !machineId || desktopMachine.value?.id === machineId) return
  try {
    const { data } = await api.GET('/machines/{id}', { params: { path: { id: machineId } } })
    desktopMachine.value = data ?? null
  } catch {
    desktopMachine.value = null
  }
}
watch(sessionOpen, () => void loadDesktopMachine(), { immediate: true })

/** L'échéance de la session passée, l'état est relu (le serveur l'a close). */
watch(now, () => {
  const ends = action.value?.session_ends_at
  if (sessionOpen.value && ends && new Date(ends).getTime() <= now.value) void reloadAction()
})

async function stopSession() {
  if (stopping.value) return
  stopping.value = true
  decisionError.value = null
  try {
    const { data, error } = await api.POST('/ai-actions/{id}/stop', { params: { path: { id: id.value } } })
    if (data) {
      action.value = data
      toast.add({ title: t('aiActions.detail.stoppedToast'), icon: 'i-material-symbols-check-circle-outline-rounded' })
      return
    }
    decisionError.value = errorText(errorCode(error))
    await reloadAction()
  } catch {
    decisionError.value = errorText(undefined)
  } finally {
    stopping.value = false
  }
}

async function refuse() {
  if (!canDecide.value || busy.value) return
  busy.value = 'refuse'
  decisionError.value = null
  try {
    const text = note.value.trim()
    const { data, error } = await api.POST('/ai-actions/{id}/refuse', { params: { path: { id: id.value } }, body: { note: text ? text : null } })
    if (data) {
      action.value = data
      refusing.value = false
      toast.add({ title: t('aiActions.detail.refusedToast'), icon: 'i-material-symbols-check-circle-outline-rounded' })
      void pendingCounter.refresh()
      return
    }
    const code = errorCode(error)
    decisionError.value = errorText(code)
    if (code && RELOAD_ON.has(code)) await reloadAction()
  } catch {
    decisionError.value = errorText(undefined)
  } finally {
    busy.value = null
  }
}

/**
 * Connexion trop ancienne pour valider : déconnexion, puis connexion avec retour sur CETTE page
 * (`?org=` compris : à la reconnexion, l'organisation active redevient la première de la personne).
 */
// ---------------------------------------------------------------- « mode sudo » : code TOTP

const twoFactorEnabled = computed(() => (user.value as { twoFactorEnabled?: boolean | null } | null)?.twoFactorEnabled === true)
const stepUpOpen = ref(false)
const stepUpCode = ref('')
const stepUpError = ref<string | null>(null)
const stepUpBusy = ref(false)
const stepUpDigits = computed(() => stepUpCode.value.replace(/\D/g, ''))

function openStepUp() {
  stepUpCode.value = ''
  stepUpError.value = null
  stepUpOpen.value = true
}

/** Code juste : session reconfirmée, nouveau jeton (il porte `auth_time`), puis la validation repart. */
async function confirmStepUp() {
  if (stepUpDigits.value.length !== 6 || stepUpBusy.value) return
  stepUpBusy.value = true
  stepUpError.value = null
  try {
    const { error } = await authClient.twoFactor.verifyTotp({ code: stepUpDigits.value })
    if (error) {
      // Session fermée après trop de codes faux (ou expirée) : seule la reconnexion reste.
      if (error.code !== 'INVALID_CODE' && error.status !== 429) {
        await reconnect()
        return
      }
      stepUpError.value = t(authErrorKey(error))
      stepUpCode.value = ''
      return
    }
    stepUpOpen.value = false
    resetRmmApiToken()
  } finally {
    stepUpBusy.value = false
  }
  await approve()
}

async function reconnect() {
  await authClient.signOut()
  resetRmmApiToken()
  await navigateTo({ path: '/login', query: { redirect: route.fullPath } })
}

const requesterName = computed(() => {
  const a = action.value
  if (!a) return ''
  const name = labels.person(a.requested_by)
  return a.requested_by === user.value?.id ? t('aiActions.detail.you', { name }) : name
})
const dateOf = (value: string | null | undefined) => formatDateTime(value, locale.value)

const STATUS_TONE: Record<AiAction['status'], string> = {
  pending: 'bg-(--warn-soft) text-(--warn)',
  approving: 'bg-(--warn-soft) text-(--warn)',
  approved: 'bg-(--ok-soft) text-(--ok)',
  refused: 'bg-(--err-soft) text-(--err)',
  expired: 'bg-(--surface-2) text-(--text-2)',
  cancelled: 'bg-(--surface-2) text-(--text-2)',
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <BackButton to="/ai-actions" />

    <div v-if="state === 'pending'" class="rmm-card px-5 py-16 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <div v-else-if="state === 'notMember' || state === 'notFound'" role="alert" class="rmm-card px-5 py-16 text-center text-(--text-2)" :data-test="state === 'notMember' ? 'not-member' : 'not-found'">
      {{ state === 'notMember' ? $t('aiActions.detail.notMember') : $t('aiActions.detail.notFound') }}
    </div>
    <div v-else-if="state === 'orgError' || state === 'error' || !action" role="alert" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="load-error">
      {{ state === 'orgError' ? $t('aiActions.detail.orgError') : $t('aiActions.loadError') }}
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>

    <template v-else>
      <div class="flex items-start gap-4 flex-wrap">
        <div class="flex-1 min-w-0 flex flex-col gap-1.5">
          <h1 class="rmm-h1">{{ $t('aiActions.detail.title') }}</h1>
          <p class="m-0 text-(--text-2)">{{ $t(`aiActions.kind.${action.kind}`) }} · {{ $t('aiActions.detail.subtitle', { date: dateOf(action.created_at) }) }}</p>
        </div>
        <span class="rmm-pill" :class="STATUS_TONE[action.status]" data-test="status">{{ $t(`aiActions.status.${action.status}`) }}</span>
      </div>

      <!-- Qui demande, pour qui, jusqu'à quand. -->
      <div class="rmm-card p-5 grid grid-cols-[repeat(auto-fit,minmax(200px,1fr))] gap-4">
        <div class="flex flex-col gap-1">
          <span class="text-xs text-(--text-2)">{{ $t('aiActions.detail.client') }}</span>
          <span class="flex items-center gap-1.5 font-semibold min-w-0" data-test="client"><RmmIcon name="hub" :size="18" class="text-(--accent)" /><span class="truncate">{{ $t('aiActions.detail.clientAgent', { name: labels.client(action.client_id) }) }}</span></span>
        </div>
        <div class="flex flex-col gap-1">
          <span class="text-xs text-(--text-2)">{{ $t('aiActions.detail.requester') }}</span>
          <span class="flex items-center gap-1.5 font-semibold" data-test="requester"><RmmIcon name="person" :size="18" class="text-(--accent)" />{{ requesterName }}</span>
        </div>
        <div v-if="action.shell" class="flex flex-col gap-1">
          <span class="text-xs text-(--text-2)">{{ $t('aiActions.detail.shell') }}</span>
          <span class="font-semibold" data-test="shell">{{ $t(`executions.shell.${action.shell}`) }}</span>
        </div>
        <div v-if="action.kind === 'execution'" class="flex flex-col gap-1">
          <span class="text-xs text-(--text-2)">{{ $t('aiActions.detail.timeout') }}</span>
          <span class="font-mono" data-test="timeout">{{ action.timeout_secs ? $t('aiActions.detail.timeoutValue', { n: action.timeout_secs }) : $t('aiActions.detail.timeoutDefault') }}</span>
        </div>
        <div v-if="action.status === 'pending'" class="flex flex-col gap-1">
          <span class="text-xs text-(--text-2)">{{ $t('aiActions.detail.expiry') }}</span>
          <span class="flex items-center gap-1.5 font-mono font-semibold" :class="remainingSeconds < 120 ? 'text-(--err)' : ''" data-test="remaining">
            <RmmIcon :name="remainingSeconds > 0 ? 'schedule' : 'timer-off'" :size="18" />{{ remainingSeconds > 0 ? remainingText : $t('aiActions.detail.expiredShort') }}
          </span>
        </div>
      </div>

      <!-- Contexte d'exécution, en évidence : SYSTEM = tous les droits. -->
      <div
        v-if="action.context"
        class="flex items-start gap-3.5 px-5 py-4 rounded-(--radius) border-2"
        :class="action.context === 'system' ? 'border-(--err) bg-(--err-soft)' : 'border-(--accent) bg-(--accent-soft)'"
        data-test="context"
      >
        <RmmIcon :name="action.context === 'system' ? 'shield' : 'person'" :size="28" :class="action.context === 'system' ? 'text-(--err)' : 'text-(--accent)'" />
        <div class="flex flex-col gap-0.5">
          <span class="text-xs uppercase tracking-[0.06em] text-(--text-2)">{{ $t('aiActions.detail.context') }}</span>
          <span class="text-[20px] font-bold" data-test="context-value">{{ $t(`executions.context.${action.context}`) }}</span>
          <span class="text-[13px]">{{ action.context === 'system' ? $t('aiActions.detail.contextSystem') : $t('aiActions.detail.contextUser') }}</span>
        </div>
      </div>

      <!-- Justification : texte de l'agent, présenté comme tel (une donnée, pas une vérification). -->
      <section class="flex flex-col gap-2 px-5 py-4 rounded-(--radius) border-2 border-dashed border-(--warn) bg-(--surface)" data-test="reason">
        <span class="flex items-center gap-1.5 rmm-label text-(--warn)" data-test="reason-label"><RmmIcon name="hub" :size="16" />{{ $t('aiActions.detail.reasonLabel') }}</span>
        <blockquote class="m-0 pl-3 border-l-2 border-(--border) italic whitespace-pre-wrap break-words" data-test="reason-text">{{ action.reason }}</blockquote>
        <span class="text-xs text-(--text-2)">{{ $t('aiActions.detail.reasonHint') }}</span>
      </section>

      <!-- Session de dépannage visuel (lot B) : ce que l'agent pourra faire. -->
      <div v-if="action.kind === 'desktop_session'" role="note" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-[13px]" data-test="desktop-scope">
        <RmmIcon name="desktop-windows" :size="18" class="text-(--warn)" />
        <span class="flex flex-col gap-1">
          <span>{{ $t('aiActions.detail.desktop', { machine: machines[0]?.hostname ?? machines[0]?.id ?? '', minutes: action.duration_minutes ?? 0 }) }}</span>
          <span class="text-(--text-2)" data-test="desktop-consent">{{ $t('aiActions.detail.consentNote') }}</span>
        </span>
      </div>

      <!-- Appareils. -->
      <section class="flex flex-col gap-2.5">
        <span class="rmm-section-title">{{ $t('aiActions.detail.machines', { count: machines.length }) }}</span>
        <div class="rmm-card">
          <div v-for="(m, i) in shownMachines" :key="m.id" class="flex items-center gap-4 px-5 py-2.5" :class="i > 0 ? 'border-t border-(--border)' : ''" data-test="machine-row">
            <RmmIcon name="desktop-windows" :size="18" class="text-(--text-2)" />
            <span class="flex-1 min-w-0 flex flex-col">
              <span class="font-medium truncate" :class="m.hostname ? '' : 'font-mono text-xs'">{{ m.hostname ?? m.id }}</span>
              <span class="text-xs text-(--text-2)">{{ m.os_family ? $t(`devices.os.${m.os_family}`) : $t('devices.unknownOs') }}</span>
            </span>
            <DeviceStatusPill v-if="m.available && m.status" :status="m.status" />
            <span v-else class="rmm-pill bg-(--warn-soft) text-(--warn)" data-test="machine-removed">{{ $t('aiActions.detail.machineRemoved') }}</span>
          </div>
        </div>
        <button v-if="machines.length > MACHINES_FOLDED" type="button" class="rmm-btn self-start" data-test="machines-toggle" @click="machinesExpanded = !machinesExpanded">
          {{ machinesExpanded ? $t('aiActions.detail.showLess') : $t('aiActions.detail.showAll', { count: machines.length - MACHINES_FOLDED }) }}
        </button>
      </section>

      <!-- Script intégral, tel qu'il sera exécuté. -->
      <section v-if="action.script_body != null" class="flex flex-col gap-2.5">
        <span class="rmm-section-title">{{ $t('aiActions.detail.script') }}</span>
        <p class="m-0 text-[13px] text-(--text-2)" data-test="script-origin">
          {{ action.script_id ? $t('aiActions.detail.library', { name: scriptName ?? action.script_id }) : $t('aiActions.detail.inline') }}
        </p>
        <ScriptViewer :script="action.script_body" :sha256="action.script_sha256" />
      </section>

      <!-- Paramètres figés (variables d'environnement du script), jamais secrets. -->
      <section v-if="action.parameters?.length" class="flex flex-col gap-2.5" data-test="parameters">
        <span class="rmm-section-title">{{ $t('aiActions.detail.parameters') }}</span>
        <dl class="m-0 grid grid-cols-[minmax(120px,auto)_1fr] gap-x-4 gap-y-1.5 text-[13px]">
          <template v-for="p in action.parameters" :key="p.name">
            <dt class="font-mono font-semibold">{{ p.name }}</dt>
            <dd class="m-0 font-mono break-all">{{ p.secret ? $t('scripts.parameters.masked') : p.value }}</dd>
          </template>
        </dl>
      </section>

      <!-- Décision. -->
      <section class="rmm-card p-5 flex flex-col gap-4" data-test="decision">
        <template v-if="action.status === 'approved'">
          <p class="m-0 flex items-center gap-2" data-test="approved"><RmmIcon name="check-circle" :size="18" class="text-(--ok)" />{{ $t('aiActions.detail.approved', { name: labels.person(action.decided_by), date: dateOf(action.decided_at) }) }}</p>
          <template v-if="isDesktop">
            <div v-if="sessionOpen" class="flex items-center gap-3 flex-wrap" data-test="session-live">
              <span class="flex-1 min-w-[200px] flex items-center gap-2 font-semibold"><RmmIcon name="desktop-windows" :size="18" class="text-(--warn)" />{{ $t('aiActions.detail.sessionLive', { time: dateOf(action.session_ends_at) }) }}</span>
              <button type="button" class="rmm-btn rmm-btn--danger" :disabled="stopping" data-test="stop-session" @click="stopSession">
                <RmmIcon name="stop-circle" :size="18" />{{ $t('aiActions.detail.stopSession') }}
              </button>
            </div>
            <p v-else-if="action.session_closed_at" class="m-0 text-(--text-2)" data-test="session-closed">{{ $t('aiActions.detail.sessionClosed', { date: dateOf(action.session_closed_at) }) }}</p>
          </template>
          <NuxtLink v-if="action.execution_id" :to="`/executions/${action.execution_id}`" class="rmm-btn rmm-btn--primary self-start no-underline hover:no-underline" data-test="open-execution">
            <RmmIcon name="open-in-new" :size="18" />{{ $t('aiActions.detail.openExecution') }}
          </NuxtLink>
        </template>
        <template v-else-if="action.status === 'refused'">
          <p class="m-0 flex items-center gap-2" data-test="refused"><RmmIcon name="block" :size="18" class="text-(--err)" />{{ $t('aiActions.detail.refused', { name: labels.person(action.decided_by), date: dateOf(action.decided_at) }) }}</p>
          <p v-if="action.decision_note" class="m-0 text-[13px] text-(--text-2) whitespace-pre-wrap" data-test="refused-note">{{ $t('aiActions.detail.refusedNote', { note: action.decision_note }) }}</p>
        </template>
        <p v-else-if="action.status === 'expired' || (action.status === 'pending' && remainingSeconds === 0)" class="m-0" data-test="expired">{{ $t('aiActions.detail.expired') }}</p>
        <p v-else-if="action.status === 'cancelled'" class="m-0" data-test="cancelled">{{ $t('aiActions.detail.cancelled') }}</p>
        <p v-else-if="action.status === 'approving'" class="m-0" data-test="approving">{{ $t('aiActions.detail.approving') }}</p>
        <template v-else>
          <p v-if="!action.mine" role="note" class="m-0 text-(--text-2)" data-test="not-mine">{{ $t('aiActions.detail.notMine', { name: labels.person(action.requested_by) }) }}</p>
          <p v-else-if="meStatus === 'success' && !canRun" role="note" class="m-0 text-(--text-2)" data-test="not-allowed">{{ isDesktop ? $t('aiActions.detail.notAllowedDesktop') : $t('aiActions.detail.notAllowed') }}</p>
          <template v-else>
            <div v-if="onlineCount === 0" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-[13px]" data-test="none-online">
              <RmmIcon name="cloud-off" :size="18" class="text-(--err)" />
              <span>{{ $t('aiActions.detail.noneOnline') }}</span>
            </div>
            <div v-else-if="offlineCount > 0" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-[13px]" data-test="offline-warning">
              <RmmIcon name="warning" :size="18" class="text-(--warn)" />
              <span>{{ $t('aiActions.detail.offlineWarning', { count: offlineCount }) }}</span>
            </div>

            <div v-if="reauth" role="alert" class="flex items-center gap-3 flex-wrap px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-[13px]" data-test="reauth">
              <RmmIcon name="lock" :size="18" class="text-(--warn)" />
              <span class="flex-1 min-w-[200px]">{{ $t('aiActions.detail.reauth') }}</span>
              <button type="button" class="rmm-btn rmm-btn--primary" data-test="reauth-button" @click="reconnect"><RmmIcon name="logout" :size="18" />{{ $t('aiActions.detail.reauthButton') }}</button>
            </div>

            <div v-if="refusing" class="flex flex-col gap-1.5" data-test="refuse-form">
              <label class="flex flex-col gap-1.5">
                <span class="rmm-label">{{ $t('aiActions.detail.refuseNote') }}</span>
                <textarea v-model="note" class="rmm-input min-h-20 py-2" maxlength="500" :placeholder="$t('aiActions.detail.refuseNotePlaceholder')" data-test="refuse-note" />
              </label>
            </div>

            <FormError :message="decisionError" />

            <div class="flex justify-end gap-2.5 flex-wrap">
              <template v-if="refusing">
                <button type="button" class="rmm-btn" :disabled="busy !== null" @click="refusing = false">{{ $t('common.cancel') }}</button>
                <button type="button" class="rmm-btn rmm-btn--danger" :disabled="busy !== null || !canDecide" data-test="refuse-confirm" @click="refuse">
                  <RmmIcon name="block" :size="18" />{{ $t('aiActions.detail.refuseConfirm') }}
                </button>
              </template>
              <template v-else>
                <button type="button" class="rmm-btn" :disabled="busy !== null || !canDecide" data-test="refuse" @click="refusing = true">
                  <RmmIcon name="block" :size="18" />{{ $t('aiActions.detail.refuse') }}
                </button>
                <button type="button" class="rmm-btn rmm-btn--primary" :disabled="busy !== null || !canDecide || onlineCount === 0" data-test="approve" @click="approve">
                  <RmmIcon name="play-arrow" :size="18" />{{ isDesktop ? $t('aiActions.detail.approveDesktop') : $t('aiActions.detail.approve') }}
                </button>
              </template>
            </div>
          </template>
        </template>
        <FormError v-if="action.status !== 'pending'" :message="decisionError" />
      </section>

      <!-- Session ouverte : la personne regarde la même session que l'agent, et peut l'arrêter. -->
      <section v-if="isDesktop && sessionOpen && desktopMachine && can('remote_control')" class="flex flex-col gap-2.5" data-test="session-viewer">
        <span class="rmm-section-title">{{ $t('aiActions.detail.watchTitle') }}</span>
        <p class="m-0 text-[13px] text-(--text-2)">{{ $t('aiActions.detail.watchHint') }}</p>
        <DesktopView :key="desktopMachine.id" :machine="desktopMachine" :api-base="apiBase" :get-token="getRmmApiToken" auto-join />
      </section>

      <NuxtLink :to="userDocPath('ai-actions')" class="self-start text-[13px]" data-test="help-link">{{ $t('aiActions.detail.help') }}</NuxtLink>
    </template>

    <RmmModal
      v-model:open="stepUpOpen"
      icon="phonelink-lock"
      width="460px"
      :title="$t('aiActions.detail.stepUp.title')"
      :description="$t('aiActions.detail.stepUp.description')"
      :primary-label="$t('aiActions.detail.stepUp.confirm')"
      :primary-disabled="stepUpBusy || stepUpDigits.length !== 6"
      @primary="confirmStepUp"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.twoFactor.codeLabel') }}</span>
        <input v-model="stepUpCode" inputmode="numeric" maxlength="6" autocomplete="one-time-code" autofocus :placeholder="$t('auth.twoFactor.codePlaceholder')" class="rmm-input font-mono" data-test="step-up-code">
      </label>
      <FormError :message="stepUpError" />
      <button type="button" class="self-start bg-transparent border-0 p-0 text-[13px] text-(--accent) cursor-pointer hover:underline" data-test="step-up-reconnect" @click="reconnect">{{ $t('aiActions.detail.stepUp.reconnect') }}</button>
    </RmmModal>
  </div>
</template>
