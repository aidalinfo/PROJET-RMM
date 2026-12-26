<script setup lang="ts">
// « Utilisateurs » (maquette §3.8), onglet Utilisateurs : membres de l'organisation active et invitations
// en attente. Invitation, changement de rôle et retrait sont réservés aux rôles qui en ont le droit
// (shared/access.ts) ; le serveur le revérifie (S10).
import { assignableRoles, hasRole } from '#shared/access'

import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'
import { accountPill, type AccountState, twoFactorKey, twoFactorState } from '~/utils/members'
import type { MoreMenuItem } from '~/utils/more-menu'

interface MemberRow {
  memberId: string
  userId: string
  name: string
  email: string
  role: string
  /** `null` quand le rôle connecté ne voit pas ce champ (lecteur, technicien). */
  twoFactorEnabled: boolean | null
  joinedAt: string
  lastSignInAt: string | null
  /** Accès désactivé (appartenance désactivée ou compte banni) ; absent d'une console plus ancienne que le serveur. */
  disabled?: boolean
  membershipDisabled?: boolean
  /** Exigences posées sur le compte (issue #315) ; `null` pour qui ne gère pas les membres. */
  twoFactorRequired?: boolean | null
  passwordChangeRequired?: boolean | null
}

/** Actions d'administration sur un membre (server/lib/member-admin.ts). */
type MemberAction = 'disable' | 'enable' | 'require-two-factor' | 'reset-two-factor' | 'require-password-change' | 'send-password-reset' | 'revoke-sessions'

interface InvitationRow {
  id: string
  email: string
  role: string
  status: string
  expiresAt: string | Date
}

const { t, locale } = useI18n()
const toast = useToast()
const { user, role, activeOrganizationId, activeOrganization, allowed } = useConsole()

useBreadcrumbs(['nav.users'])
useHead({ title: () => t('users.title') })

const { data: members, status, error, refresh } = await useFetch<MemberRow[]>('/api/console/members', {
  key: 'console-members',
  watch: [activeOrganizationId],
  immediate: !!activeOrganizationId.value,
})

const invitations = ref<InvitationRow[]>([])
async function loadInvitations() {
  invitations.value = []
  if (!activeOrganizationId.value || !allowed('invitation', 'create')) return
  const { data } = await authClient.organization.listInvitations({ query: { organizationId: activeOrganizationId.value } })
  invitations.value = ((data ?? []) as InvitationRow[]).filter((i) => i.status === 'pending')
}
watch([activeOrganizationId, role], loadInvitations, { immediate: true })

async function reloadAll() {
  await Promise.all([refresh(), loadInvitations()])
}

const canInvite = computed(() => allowed('invitation', 'create'))
const canManage = computed(() => allowed('member', 'update'))
const canRemove = computed(() => allowed('member', 'delete'))
const canCancel = computed(() => allowed('invitation', 'cancel'))
const roleChoices = computed(() => assignableRoles(role.value))

const dateFmt = computed(() => new Intl.DateTimeFormat(locale.value === 'en' ? 'en-GB' : 'fr-FR', { dateStyle: 'medium', timeStyle: 'short' }))
function fmt(value: string | Date | null): string {
  return value ? dateFmt.value.format(new Date(value)) : t('users.never')
}

// État du compte (#125) : Actif, Invité, Désactivé, à côté du nom au bureau, en haut à droite de la fiche
// au téléphone ; pour les administrateurs seulement (`accountPill`).
const ACCOUNT_PILL: Record<AccountState, string> = {
  active: 'bg-(--ok-soft) text-(--ok)',
  invited: 'bg-(--surface-2) text-(--text-2)',
  // Gris, pas orange (recette du 9/12, écart K) : l'orange signale ce qui demande une action.
  disabled: 'bg-(--surface-2) text-(--text-2)',
}
function roleLabel(r: string): string {
  return t(`roles.${r.split(',')[0]}`)
}

function rolePillClass(r: string): string {
  if (hasRole(r, 'owner') || hasRole(r, 'admin')) return 'bg-(--accent-soft) text-(--accent-strong)'
  if (hasRole(r, 'viewer')) return 'bg-(--surface-2) text-(--text-2)'
  return 'bg-(--surface-2) text-(--text)'
}

const subtitle = computed(() =>
  // Pluriels accordés (recette du 9/12, écart J) : « 1 invitation en attente », « 4 membres ».
  t('users.subtitle', {
    organization: activeOrganization.value.data?.name ?? '',
    members: t('users.membersCount', { n: members.value?.length ?? 0 }, members.value?.length ?? 0),
    invitations: t('users.invitationsCount', { n: invitations.value.length }, invitations.value.length),
  }),
)

// Invitation (maquette « Inviter des utilisateurs »).
const inviteOpen = ref(false)
const inviteEmails = ref<string[]>([])
const inviteDraft = ref('')
const inviteRole = ref<string>('technician')
const invitePending = ref(false)
const inviteError = ref<string | null>(null)
const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/

function openInvite() {
  inviteEmails.value = []
  inviteDraft.value = ''
  inviteRole.value = 'technician'
  inviteError.value = null
  reauth.value = false
  inviteOpen.value = true
}

function addDraft() {
  const parts = inviteDraft.value.split(/[,;\s]+/).map((s) => s.trim()).filter(Boolean)
  for (const p of parts) if (!inviteEmails.value.includes(p)) inviteEmails.value.push(p)
  inviteDraft.value = ''
}

function onDraftKey(e: KeyboardEvent) {
  if (['Enter', ',', ';', 'Tab'].includes(e.key) && inviteDraft.value.trim()) {
    e.preventDefault()
    addDraft()
  } else if (e.key === 'Backspace' && !inviteDraft.value && inviteEmails.value.length) {
    inviteEmails.value.pop()
  }
}

const allInviteEmails = computed(() => (inviteDraft.value.trim() ? [...inviteEmails.value, inviteDraft.value.trim()] : inviteEmails.value))
const inviteInvalid = computed(() => allInviteEmails.value.some((e) => !EMAIL_RE.test(e)))
const inviteCount = computed(() => allInviteEmails.value.filter((e) => EMAIL_RE.test(e)).length)

async function sendInvites() {
  addDraft()
  if (inviteInvalid.value || inviteCount.value === 0) return
  inviteError.value = null
  invitePending.value = true
  try {
    const sent: string[] = []
    let needsIdentity = false
    for (const email of inviteEmails.value) {
      const { error: err } = await authClient.organization.inviteMember({ email, role: inviteRole.value as 'technician', organizationId: activeOrganizationId.value ?? undefined })
      if (err?.code === 'REAUTH_REQUIRED') {
        needsIdentity = true
        break
      }
      if (err) {
        inviteError.value = `${email} : ${t(authErrorKey(err))}`
        break
      }
      sent.push(email)
    }
    inviteEmails.value = inviteEmails.value.filter((e) => !sent.includes(e))
    if (sent.length) toast.add({ title: sent.length > 1 ? t('users.invite.sentMany', { n: sent.length }) : t('users.invite.sentOne', { email: sent[0] }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    if (!inviteError.value && !needsIdentity) inviteOpen.value = false
    await loadInvitations()
    if (needsIdentity) askIdentity(sendInvites)
  } finally {
    invitePending.value = false
  }
}

// « Annuler l'invitation » dans le « ⋯ » de la ligne, en rouge, jamais en croix seule (écart A).
function invitationMenu(inv: InvitationRow): MoreMenuItem[] {
  return [{ label: t('users.invite.cancel'), icon: 'i-material-symbols-cancel-outline-rounded', danger: true, test: 'more-cancel-invitation', onSelect: () => void cancelInvitation(inv) }]
}

async function cancelInvitation(inv: InvitationRow) {
  const { error: err } = await authClient.organization.cancelInvitation({ invitationId: inv.id })
  if (err) {
    toast.add({ title: t(authErrorKey(err)), color: 'error' })
    return
  }
  toast.add({ title: t('users.invite.cancelled', { email: inv.email }), icon: 'i-material-symbols-check-circle-outline-rounded' })
  await loadInvitations()
}

// Fiche membre (maquette « Fiche utilisateur »).
const selected = ref<MemberRow | null>(null)
const selectedRole = ref('')
const drawerPending = ref(false)
const drawerError = ref<string | null>(null)
const drawerOpen = computed({
  get: () => selected.value !== null,
  set: (v) => {
    if (!v) selected.value = null
  },
})

function openMember(m: MemberRow) {
  selected.value = m
  selectedRole.value = m.role
  drawerError.value = null
  reauth.value = false
}

const isSelf = computed(() => selected.value?.userId === user.value?.id)
const selectedIsOwner = computed(() => hasRole(selected.value?.role, 'owner'))
const canEditSelected = computed(() => canManage.value && !isSelf.value && (!selectedIsOwner.value || roleChoices.value.includes('owner')))
const canRemoveSelected = computed(() => canRemove.value && !isSelf.value && (!selectedIsOwner.value || roleChoices.value.includes('owner')))

async function saveMember() {
  if (!selected.value || selectedRole.value === selected.value.role) {
    selected.value = null
    return
  }
  drawerPending.value = true
  drawerError.value = null
  try {
    const { error: err } = await authClient.organization.updateMemberRole({ memberId: selected.value.memberId, role: selectedRole.value as 'technician', organizationId: activeOrganizationId.value ?? undefined })
    if (err) {
      if (err.code === 'REAUTH_REQUIRED') askIdentity(saveMember)
      else drawerError.value = t(authErrorKey(err))
      return
    }
    toast.add({ title: t('users.member.updated', { name: selected.value.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    selected.value = null
    await refresh()
  } finally {
    drawerPending.value = false
  }
}

const confirmRemove = ref(false)
async function removeMember() {
  if (!selected.value) return
  drawerPending.value = true
  try {
    const { error: err } = await authClient.organization.removeMember({ memberIdOrEmail: selected.value.memberId, organizationId: activeOrganizationId.value ?? undefined })
    confirmRemove.value = false
    if (err) {
      // Retrait : preuve d'identité de moins de 15 minutes (issue #68).
      if (err.code === 'REAUTH_REQUIRED') {
        askIdentity(removeMember)
        return
      }
      drawerError.value = t(authErrorKey(err))
      return
    }
    toast.add({ title: t('users.member.removed', { name: selected.value.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    selected.value = null
    await refresh()
  } finally {
    drawerPending.value = false
  }
}

// Actions d'administration (issue #315) : propriétaire et administrateur, jamais sur soi-même, un
// propriétaire seulement par un propriétaire. Le serveur revérifie tout (règles, verrou, audit).
const canActOnSelected = computed(() => canManage.value && !isSelf.value && (!selectedIsOwner.value || roleChoices.value.includes('owner')))
const memberActions = computed<{ action: MemberAction; label: string; icon: string; danger?: boolean }[]>(() => {
  const m = selected.value
  if (!m) return []
  const list: { action: MemberAction; label: string; icon: string; danger?: boolean }[] = []
  if (!m.twoFactorRequired) list.push({ action: 'require-two-factor', label: t('users.member.actions.requireTwoFactor'), icon: 'phonelink-lock' })
  if (m.twoFactorEnabled) list.push({ action: 'reset-two-factor', label: t('users.member.actions.resetTwoFactor'), icon: 'restart-alt', danger: true })
  if (!m.passwordChangeRequired) list.push({ action: 'require-password-change', label: t('users.member.actions.requirePasswordChange'), icon: 'password' })
  list.push({ action: 'send-password-reset', label: t('users.member.actions.sendPasswordReset'), icon: 'lock-reset' })
  list.push({ action: 'revoke-sessions', label: t('users.member.actions.revokeSessions'), icon: 'logout' })
  // Un compte banni par l'instance est « désactivé » sans que l'organisation puisse le réactiver.
  list.push(m.membershipDisabled ? { action: 'enable', label: t('users.member.actions.enable'), icon: 'check-circle' } : { action: 'disable', label: t('users.member.actions.disable'), icon: 'block', danger: true })
  return list
})

const pendingAction = ref<MemberAction | null>(null)
const confirmActionOpen = computed({
  get: () => pendingAction.value !== null,
  set: (v) => {
    if (!v) pendingAction.value = null
  },
})
// Textes de la fenêtre : la dernière action choisie, pour qu'ils restent affichés pendant sa fermeture.
const shownAction = ref<MemberAction>('disable')
const shownItem = ref<{ label: string; icon: string; danger?: boolean } | null>(null)
function askAction(item: { action: MemberAction; label: string; icon: string; danger?: boolean }) {
  shownAction.value = item.action
  shownItem.value = item
  reauth.value = false
  pendingAction.value = item.action
}

function errorCodeOf(error: unknown): string | undefined {
  return (error as { data?: { data?: { code?: string } } })?.data?.data?.code
}

async function runMemberAction(action: MemberAction | null = pendingAction.value) {
  const m = selected.value
  if (!m || !action) return
  drawerPending.value = true
  drawerError.value = null
  try {
    const res = await $fetch<{ ok: boolean; notified: boolean | null }>(`/api/console/members/${encodeURIComponent(m.memberId)}/actions`, { method: 'POST', body: { action } })
    pendingAction.value = null
    toast.add({ title: t(`users.member.actions.done.${action}`, { name: m.name }), description: res.notified !== false ? undefined : t('users.member.actions.notNotified'), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await refresh()
    selected.value = (members.value ?? []).find((x) => x.memberId === m.memberId) ?? null
  } catch (error) {
    const code = errorCodeOf(error)
    if (code === 'REAUTH_REQUIRED') {
      // La confirmation se ferme : le bandeau « Me reconnecter » ou la saisie du code ne reste pas derrière elle.
      pendingAction.value = null
      askIdentity(() => runMemberAction(action))
      return
    }
    pendingAction.value = null
    drawerError.value = t(authErrorKey({ code: code ?? 'MEMBER_ACTION_FAILED' }))
  } finally {
    drawerPending.value = false
  }
}

// Preuve d'identité de l'administrateur (issue #68) : code TOTP s'il a la double authentification (la
// session est reconfirmée, puis l'action repart), sinon nouvelle connexion.
const twoFactorEnabled = computed(() => (user.value as { twoFactorEnabled?: boolean | null } | null)?.twoFactorEnabled === true)
const stepUpOpen = ref(false)
const stepUpCode = ref('')
const stepUpError = ref<string | null>(null)
const stepUpBusy = ref(false)
const reauth = ref(false)
// Bandeau et erreur sont en bas de la fiche, sous le bord visible d'une fenêtre peu haute : on y défile.
const drawerNotice = ref<HTMLElement | null>(null)
watch([reauth, drawerError], ([asked, message]) => {
  if (asked || message) drawerNotice.value?.scrollIntoView?.({ block: 'nearest' })
}, { flush: 'post' })
const stepUpDigits = computed(() => stepUpCode.value.replace(/\D/g, ''))
let retryAfterStepUp: (() => Promise<void>) | null = null

function askIdentity(retry: () => Promise<void>) {
  if (!twoFactorEnabled.value) {
    reauth.value = true
    return
  }
  retryAfterStepUp = retry
  stepUpCode.value = ''
  stepUpError.value = null
  stepUpOpen.value = true
}

async function confirmStepUp() {
  if (stepUpDigits.value.length !== 6 || stepUpBusy.value) return
  stepUpBusy.value = true
  stepUpError.value = null
  try {
    const { error: err } = await authClient.twoFactor.verifyTotp({ code: stepUpDigits.value })
    if (err) {
      // Session fermée après trop de codes faux (ou expirée) : seule la reconnexion reste.
      if (err.code !== 'INVALID_CODE' && err.status !== 429) {
        await reconnect()
        return
      }
      stepUpError.value = t(authErrorKey(err))
      stepUpCode.value = ''
      return
    }
    stepUpOpen.value = false
  } finally {
    stepUpBusy.value = false
  }
  const retry = retryAfterStepUp
  retryAfterStepUp = null
  if (retry) await retry()
}

async function reconnect() {
  await authClient.signOut()
  resetRmmApiToken()
  await navigateTo({ path: '/login', query: { redirect: '/users' } })
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="rmm-page-head" data-test="page-head">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('users.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ subtitle }}</p>
      </div>
      <button v-if="canInvite" type="button" class="rmm-btn rmm-btn--primary" @click="openInvite">
        <RmmIcon name="person-add" :size="18" />{{ $t('users.invite.action') }}
      </button>
    </div>

    <div v-if="!activeOrganizationId" class="rmm-card px-5 py-16 text-center text-(--text-2)">{{ $t('users.noOrganization') }}</div>
    <ErrorState v-else-if="error" card :title="$t('users.loadError')" @retry="reloadAll" />
    <div v-else class="rmm-card overflow-x-auto">
      <div class="min-w-[880px] rmm-list">
        <div class="rmm-list__head grid grid-cols-[minmax(260px,2fr)_150px_190px_170px_36px] gap-4 px-5 py-3 border-b border-(--border) text-small font-medium text-(--text-2)">
          <span>{{ $t('users.columns.user') }}</span><span>{{ $t('users.columns.role') }}</span><span>{{ $t('users.columns.twoFactor') }}</span><span>{{ $t('users.columns.lastSignIn') }}</span><span />
        </div>
        <template v-if="status === 'pending' && !members">
          <div v-for="i in 4" :key="i" class="rmm-list__row grid grid-cols-[minmax(260px,2fr)_150px_190px_170px_36px] gap-4 items-center px-5 py-3.5 border-b border-(--border)">
            <div class="flex items-center gap-3"><div class="size-[38px] rounded-full bg-(--surface-2)" /><div class="h-3 w-40 rounded bg-(--surface-2)" /></div>
            <div class="h-3 w-20 rounded bg-(--surface-2)" /><div class="h-3 w-24 rounded bg-(--surface-2)" /><div class="h-3 w-28 rounded bg-(--surface-2)" /><span />
          </div>
        </template>
        <div
          v-for="m in members ?? []"
          :key="m.memberId"
          class="rmm-list__row grid grid-cols-[minmax(260px,2fr)_150px_190px_170px_36px] gap-4 items-center px-5 py-3.5 border-b border-(--border) cursor-pointer hover:bg-(--surface-2)"
          @click="openMember(m)"
        >
          <div class="rmm-list__name flex items-center gap-3 min-w-0">
            <div class="rmm-avatar size-[38px] flex-none rounded-full grid place-items-center font-semibold text-ui" :style="avatarStyle(m.email)" data-test="member-avatar">{{ initials(m.name) }}</div>
            <div class="min-w-0">
              <div class="rmm-list__title font-semibold">{{ m.name }}<span v-if="m.userId === user?.id" class="ml-2 text-small font-normal text-(--text-3)">{{ $t('users.you') }}</span><span v-if="accountPill(m.disabled ? 'disabled' : 'active', canManage)" class="max-sm:hidden ml-2 rmm-pill align-middle font-normal" :class="ACCOUNT_PILL[m.disabled ? 'disabled' : 'active']" data-test="member-account-pill">{{ $t(`users.account.${m.disabled ? 'disabled' : 'active'}`) }}</span></div>
              <div class="text-ui text-(--text-2) truncate">{{ m.email }}</div>
            </div>
          </div>
          <span v-if="accountPill(m.disabled ? 'disabled' : 'active', canManage)" class="rmm-list__state sm:hidden" data-test="member-account-state"><span class="rmm-pill" :class="ACCOUNT_PILL[m.disabled ? 'disabled' : 'active']">{{ $t(`users.account.${m.disabled ? 'disabled' : 'active'}`) }}</span></span>
          <span class="rmm-list__desktop" :data-label="$t('users.columns.role')"><span class="rmm-pill" :class="rolePillClass(m.role)">{{ roleLabel(m.role) }}</span></span>
          <span class="rmm-list__desktop flex items-center gap-1.5 text-ui" :data-label="$t('users.columns.twoFactor')" :class="{ on: 'text-(--ok)', off: 'text-(--warn)', unknown: 'text-(--text-3)' }[twoFactorState(m.twoFactorEnabled)]" data-test="member-two-factor">
            <RmmIcon v-if="twoFactorState(m.twoFactorEnabled) !== 'unknown'" :name="m.twoFactorEnabled ? 'verified-user' : 'gpp-maybe'" :size="18" />{{ $t(twoFactorKey(m.twoFactorEnabled)) }}
          </span>
          <span class="rmm-list__desktop text-ui text-(--text-2)" :data-label="$t('users.columns.lastSignIn')">{{ fmt(m.lastSignInAt) }}</span>
          <span class="rmm-list__meta sm:hidden" data-test="member-meta">{{ roleLabel(m.role) }}<template v-if="twoFactorState(m.twoFactorEnabled) !== 'unknown'"> · <span :class="twoFactorState(m.twoFactorEnabled) === 'off' ? 'text-(--warn)' : ''">{{ $t(twoFactorKey(m.twoFactorEnabled)) }}</span></template></span>
          <button type="button" class="rmm-list__link rmm-list__link--cover size-11 min-[960px]:size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface)" :title="$t('users.member.open')" :aria-label="$t('users.member.openNamed', { name: m.name })" data-test="member-open" @click.stop="openMember(m)">
            <RmmIcon name="chevron-right" />
          </button>
        </div>
        <div v-for="inv in invitations" :key="inv.id" class="rmm-list__row grid grid-cols-[minmax(260px,2fr)_150px_190px_170px_36px] gap-4 items-center px-5 py-3.5 border-b border-(--border)">
          <div class="rmm-list__name flex items-center gap-3 min-w-0">
            <div class="size-[38px] flex-none rounded-full grid place-items-center border border-dashed border-(--text-3) text-(--text-2)"><RmmIcon name="mail" :size="18" /></div>
            <div class="min-w-0">
              <div class="rmm-list__title font-semibold truncate">{{ inv.email }}<span v-if="accountPill('invited', canManage)" class="max-sm:hidden ml-2 rmm-pill align-middle font-normal" :class="ACCOUNT_PILL.invited" data-test="invitation-account-pill">{{ $t('users.account.invited') }}</span></div>
              <div class="text-ui text-(--text-2)">{{ $t('users.invite.expires', { date: fmt(inv.expiresAt) }) }}</div>
            </div>
          </div>
          <span v-if="accountPill('invited', canManage)" class="rmm-list__state sm:hidden" data-test="invitation-account-state"><span class="rmm-pill" :class="ACCOUNT_PILL.invited">{{ $t('users.account.invited') }}</span></span>
          <span class="rmm-list__desktop" :data-label="$t('users.columns.role')"><span class="rmm-pill" :class="rolePillClass(inv.role)">{{ roleLabel(inv.role) }}</span></span>
          <span class="rmm-list__desktop flex items-center gap-1.5 text-ui text-(--text-2)" :data-label="$t('users.columns.twoFactor')"><RmmIcon name="schedule" :size="18" />{{ $t('users.twoFactor.pending') }}</span>
          <span class="rmm-list__desktop text-ui text-(--text-2)" :data-label="$t('users.columns.lastSignIn')">{{ $t('users.invite.sent') }}</span>
          <span class="rmm-list__meta sm:hidden" data-test="invitation-meta">{{ roleLabel(inv.role) }} · {{ $t('users.twoFactor.pending') }}</span>
          <span v-if="canCancel" class="rmm-list__actions" data-test="invitation-actions"><RmmMoreMenu :items="invitationMenu(inv)" :label="$t('users.invite.moreNamed', { email: inv.email })" trigger-class="size-11 min-[960px]:size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" /></span>
          <span v-else class="rmm-list__desktop" />
        </div>
        <div v-if="status === 'success' && (members?.length ?? 0) === 0 && invitations.length === 0" class="px-5 py-16 text-center text-(--text-2)">{{ $t('users.empty') }}</div>
      </div>
    </div>

    <RmmModal
      v-model:open="inviteOpen"
      icon="person-add"
      width="580px"
      :title="$t('users.invite.title')"
      :description="$t('users.invite.description', { organization: activeOrganization.data?.name ?? '' })"
      :primary-label="inviteCount > 1 ? $t('users.invite.submitMany', { n: inviteCount }) : $t('users.invite.submitOne')"
      :primary-disabled="inviteCount === 0 || inviteInvalid || invitePending"
      @primary="sendInvites"
    >
      <div class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('users.invite.emails') }}</span>
        <div class="flex flex-wrap items-center gap-1.5 min-h-11 px-2 py-1.5 rounded-(--radius-sm) border border-(--border) bg-(--surface)">
          <span v-for="(e, i) in inviteEmails" :key="e" class="inline-flex items-center gap-0.5 h-7 pl-2.5 pr-1 rounded-full text-ui" :class="EMAIL_RE.test(e) ? 'bg-(--surface-2) text-(--text)' : 'bg-(--err-soft) text-(--err)'">
            {{ e }}
            <button type="button" class="rmm-touch size-[22px] grid place-items-center rounded-full bg-transparent text-inherit cursor-pointer" :title="$t('common.remove')" @click="inviteEmails.splice(i, 1)"><RmmIcon name="close" :size="14" /></button>
          </span>
          <input
            v-model="inviteDraft"
            type="email"
            class="flex-1 min-w-[200px] h-[30px] px-1 border-none outline-none bg-transparent text-ui"
            :placeholder="inviteEmails.length ? $t('users.invite.addAnother') : $t('users.invite.placeholder')"
            @keydown="onDraftKey"
            @blur="addDraft"
          >
        </div>
        <span class="text-small" :class="inviteInvalid ? 'text-(--err)' : 'text-(--text-3)'">{{ inviteInvalid ? $t('users.invite.invalid') : $t('users.invite.hint') }}</span>
      </div>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('users.columns.role') }}</span>
        <select v-model="inviteRole" class="rmm-input cursor-pointer">
          <option v-for="r in roleChoices" :key="r" :value="r">{{ $t(`roles.${r}`) }}</option>
        </select>
        <span class="text-small text-(--text-3)">{{ $t(`roleDescriptions.${inviteRole}`) }}</span>
      </label>
      <FormError :message="inviteError" />
      <div v-if="reauth" role="alert" class="flex items-center gap-3 flex-wrap px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="invite-reauth">
        <RmmIcon name="lock" :size="18" class="text-(--warn)" />
        <span class="flex-1 min-w-[200px]">{{ $t('users.member.actions.reauth') }}</span>
        <button type="button" class="rmm-btn rmm-btn--primary" data-test="invite-reauth-button" @click="reconnect"><RmmIcon name="logout" :size="18" />{{ $t('users.member.actions.reauthButton') }}</button>
      </div>
    </RmmModal>

    <USlideover v-model:open="drawerOpen" side="right" :ui="{ content: 'max-w-[480px] bg-(--surface) border-l border-(--border) ring-0' }">
      <template #content>
        <div v-if="selected" class="flex flex-col h-full">
          <div class="flex items-start gap-4 p-6 border-b border-(--border)">
            <div class="rmm-avatar size-14 flex-none rounded-full grid place-items-center font-semibold text-section" :style="avatarStyle(selected.email)">{{ initials(selected.name) }}</div>
            <div class="flex-1 min-w-0 flex flex-col gap-1">
              <h2 class="rmm-h2 text-section!">{{ selected.name }}</h2>
              <span class="text-ui text-(--text-2)">{{ selected.email }}</span>
              <span v-if="selected.disabled" class="self-start mt-1 rmm-pill" :class="ACCOUNT_PILL.disabled" data-test="drawer-account-state"><span class="size-1.5 rounded-full bg-current" />{{ $t('users.account.disabled') }}</span>
              <span v-else class="self-start mt-1 rmm-pill bg-(--ok-soft) text-(--ok)" data-test="drawer-account-state"><span class="size-1.5 rounded-full bg-current" />{{ $t('users.member.active') }}</span>
            </div>
            <button type="button" class="rmm-icon-btn grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" :title="$t('common.close')" @click="selected = null">
              <RmmIcon name="close" />
            </button>
          </div>
          <div class="flex-1 overflow-y-auto p-6 flex flex-col gap-7">
            <div class="flex flex-col gap-3.5">
              <span class="rmm-section-title">{{ $t('users.member.access') }}</span>
              <label class="flex flex-col gap-1.5">
                <span class="rmm-label">{{ $t('users.columns.role') }}</span>
                <select v-model="selectedRole" class="rmm-input cursor-pointer" :disabled="!canEditSelected">
                  <option v-if="!roleChoices.includes(selected.role as never)" :value="selected.role">{{ $t(`roles.${selected.role.split(',')[0]}`) }}</option>
                  <option v-for="r in roleChoices" :key="r" :value="r">{{ $t(`roles.${r}`) }}</option>
                </select>
                <span class="text-small text-(--text-3)">{{ canEditSelected ? $t(`roleDescriptions.${selectedRole.split(',')[0]}`) : isSelf ? $t('users.member.selfLocked') : $t('users.member.locked') }}</span>
              </label>
            </div>
            <div class="flex flex-col gap-1.5">
              <span class="rmm-section-title mb-1.5">{{ $t('users.member.security') }}</span>
              <div class="flex justify-between gap-4 py-2.5"><span class="text-(--text-2)">{{ $t('users.columns.twoFactor') }}</span><span>{{ $t(twoFactorKey(selected.twoFactorEnabled)) }}<template v-if="selected.twoFactorRequired"> · {{ $t('users.member.actions.twoFactorRequired') }}</template></span></div>
              <div v-if="selected.passwordChangeRequired" class="flex justify-between gap-4 py-2.5 border-t border-(--border)" data-test="drawer-password-required"><span class="text-(--text-2)">{{ $t('users.member.actions.requirements') }}</span><span>{{ $t('users.member.actions.passwordChangeRequired') }}</span></div>
              <div class="flex justify-between gap-4 py-2.5 border-t border-(--border)"><span class="text-(--text-2)">{{ $t('users.columns.lastSignIn') }}</span><span>{{ fmt(selected.lastSignInAt) }}</span></div>
              <div class="flex justify-between gap-4 py-2.5 border-t border-(--border)"><span class="text-(--text-2)">{{ $t('users.member.since') }}</span><span>{{ fmt(selected.joinedAt) }}</span></div>
            </div>
            <div v-if="canManage" class="flex flex-col gap-2" data-test="member-actions">
              <span class="rmm-section-title mb-1.5">{{ $t('users.member.actions.title') }}</span>
              <template v-if="canActOnSelected">
                <button
                  v-for="a in memberActions"
                  :key="a.action"
                  type="button"
                  class="rmm-btn justify-start!"
                  :class="a.danger ? 'text-(--err)! hover:bg-(--err-soft)!' : ''"
                  :disabled="drawerPending"
                  :data-test="`member-action-${a.action}`"
                  @click="askAction(a)"
                >
                  <RmmIcon :name="a.icon" :size="18" />{{ a.label }}
                </button>
                <span class="text-small text-(--text-3)">{{ $t('users.member.actions.hint') }}</span>
              </template>
              <span v-else class="text-small text-(--text-3)">{{ isSelf ? $t('users.member.actions.selfLocked') : $t('users.member.actions.ownerLocked') }}</span>
            </div>
            <div v-if="reauth || drawerError" ref="drawerNotice" class="flex flex-col gap-3" data-test="drawer-notice">
              <div v-if="reauth" role="alert" class="flex items-center gap-3 flex-wrap px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="member-reauth">
                <RmmIcon name="lock" :size="18" class="text-(--warn)" />
                <span class="flex-1 min-w-[200px]">{{ $t('users.member.actions.reauth') }}</span>
                <button type="button" class="rmm-btn rmm-btn--primary" data-test="member-reauth-button" @click="reconnect"><RmmIcon name="logout" :size="18" />{{ $t('users.member.actions.reauthButton') }}</button>
              </div>
              <FormError :message="drawerError" />
            </div>
          </div>
          <div class="flex justify-between items-center gap-3 px-6 py-4 border-t border-(--border)">
            <button v-if="canRemoveSelected" type="button" class="rmm-btn rmm-btn--ghost text-(--err)! hover:bg-(--err-soft)!" @click="confirmRemove = true">{{ $t('users.member.remove') }}</button>
            <span v-else />
            <div class="flex gap-2">
              <button type="button" class="rmm-btn" @click="selected = null">{{ $t('common.cancel') }}</button>
              <button v-if="canEditSelected" type="button" class="rmm-btn rmm-btn--primary" :disabled="drawerPending || selectedRole === selected.role" @click="saveMember">{{ $t('common.save') }}</button>
            </div>
          </div>
        </div>
      </template>
    </USlideover>

    <RmmModal
      v-model:open="confirmRemove"
      icon="delete-forever"
      danger
      width="460px"
      :title="$t('users.member.removeTitle', { name: selected?.name ?? '' })"
      :description="$t('users.member.removeDescription', { organization: activeOrganization.data?.name ?? '' })"
      :primary-label="$t('users.member.remove')"
      :primary-disabled="drawerPending"
      @primary="removeMember"
    />

    <RmmModal
      v-model:open="confirmActionOpen"
      :icon="shownItem?.icon ?? 'person'"
      :danger="shownItem?.danger === true"
      width="460px"
      :title="$t(`users.member.actions.confirm.${shownAction}.title`, { name: selected?.name ?? '' })"
      :description="$t(`users.member.actions.confirm.${shownAction}.description`, { name: selected?.name ?? '', organization: activeOrganization.data?.name ?? '' })"
      :primary-label="shownItem?.label ?? ''"
      :primary-disabled="drawerPending"
      @primary="runMemberAction()"
    />

    <RmmModal
      v-model:open="stepUpOpen"
      icon="phonelink-lock"
      width="460px"
      :title="$t('users.member.actions.stepUp.title')"
      :description="$t('users.member.actions.stepUp.description')"
      :primary-label="$t('users.member.actions.stepUp.confirm')"
      :primary-disabled="stepUpBusy || stepUpDigits.length !== 6"
      @primary="confirmStepUp"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.twoFactor.codeLabel') }}</span>
        <input v-model="stepUpCode" inputmode="numeric" maxlength="6" autocomplete="one-time-code" autofocus :placeholder="$t('auth.twoFactor.codePlaceholder')" class="rmm-input font-mono" data-test="member-step-up-code">
      </label>
      <FormError :message="stepUpError" />
      <button type="button" class="self-start bg-transparent border-0 p-0 text-ui text-(--accent-strong) cursor-pointer hover:underline" data-test="member-step-up-reconnect" @click="reconnect">{{ $t('users.member.actions.stepUp.reconnect') }}</button>
    </RmmModal>
  </div>
</template>
