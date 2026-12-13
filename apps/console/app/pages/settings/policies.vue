<script setup lang="ts">
// Paramètres › Politiques de sécurité : fonctionnalités de l'organisation (FeaturesCard, ADR 0026),
// accès des agents IA (AiAccessCard, tout membre le voit), enregistrement des sessions terminal
// (TerminalRecordingCard, ADR 0024), page publique de téléchargement de l'agent Android
// (DownloadPageCard, ADR 0027) et liste
// d'IP de l'organisation (CDC S14, §7.6, R11 ; écart E19 :
// un éditeur de CIDR au lieu de l'interrupteur « Restreindre par adresse IP » de la maquette).
//
// Garde-fous (utils/ip-allowlist.ts, même sémantique que le serveur) : avertissement explicite avant
// `0.0.0.0/0` ou `::/0`, avant toute modification qui couperait l'IP courante de l'utilisateur (donnée
// par l'API), qui raccourcirait son accès, ou qui lèverait la restriction (liste vidée). Le serveur
// audite nominativement chaque modification ; il reste seul juge.
import type { Schemas } from '@rmm/api-client'

import RmmMoreMenu from '~/components/RmmMoreMenu.vue'
import { apiErrorKey } from '~/utils/api-errors'
import type { MoreMenuItem } from '~/utils/more-menu'
import { accessFor, assessChange, needsConfirmation, parseCidr, type AllowEntry, type ChangeAssessment, type ParsedCidr } from '~/utils/ip-allowlist'
import { formatDateTime } from '~/utils/parc-format'

type Entry = Schemas['IpEntryDto']

const { t, locale } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus, me } = useRmmMe()

useBreadcrumbs(['nav.settings', 'settings.nav.policies'])
useHead({ title: () => t('ipAllowlist.title') })

const entries = ref<Entry[]>([])
const clientIp = ref<string>('')
const state = ref<'pending' | 'success' | 'error'>('pending')
const errorText = ref<string | null>(null)
const now = ref(new Date())

async function load() {
  state.value = entries.value.length ? state.value : 'pending'
  try {
    const all: Entry[] = []
    let offset: number | null = 0
    let ip = ''
    while (offset !== null) {
      const from: number = offset
      const { data, error } = await api.GET('/ip-allowlist', { params: { query: { limit: 200, offset: from } } })
      if (error || !data) {
        state.value = 'error'
        errorText.value = t(apiErrorKey(error))
        return
      }
      all.push(...data.items)
      ip = data.client_ip
      offset = data.next_offset ?? null
    }
    entries.value = all
    clientIp.value = ip || me.value?.client_ip || ''
    now.value = new Date()
    state.value = 'success'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}
void load()

const asAllow = (list: Entry[]): AllowEntry[] => list.map((e) => ({ id: e.id, cidr: e.cidr, expires_at: e.expires_at ?? null }))
const access = computed(() => accessFor(asAllow(entries.value), clientIp.value, now.value))

function isExpired(e: Entry): boolean {
  return !e.active
}

// Expiration saisie (`datetime-local`) → ISO 8601. Vide = sans expiration.
function toIso(local: string): string | null {
  if (!local) return null
  const d = new Date(local)
  return Number.isNaN(d.getTime()) ? null : d.toISOString()
}
function toLocalInput(iso: string | null | undefined): string {
  if (!iso) return ''
  const d = new Date(iso)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`
}

// Ajout.
const cidrInput = ref('')
const labelInput = ref('')
const expiresInput = ref('')
const parsed = computed(() => parseCidr(cidrInput.value))
const cidrError = computed(() => (cidrInput.value.trim() && !parsed.value.ok ? t(`ipAllowlist.errors.${parsed.value.error}`) : null))
const expiresIso = computed(() => toIso(expiresInput.value))
const expiresInvalid = computed(() => !!expiresInput.value && (!expiresIso.value || new Date(expiresIso.value) <= new Date()))
const canAdd = computed(() => parsed.value.ok && labelInput.value.trim().length > 0 && labelInput.value.trim().length <= 200 && !expiresInvalid.value)
const addPending = ref(false)
const formError = ref<string | null>(null)

// Confirmation des changements à risque.
interface PendingChange {
  kind: 'add' | 'delete' | 'update'
  assessment: ChangeAssessment
  cidr: string
  run: () => Promise<boolean>
}
const pendingChange = ref<PendingChange | null>(null)
const acknowledged = ref(false)
const confirmOpen = computed({
  get: () => pendingChange.value !== null,
  set: (v) => {
    if (!v) pendingChange.value = null
  },
})
const confirmPending = ref(false)

async function guard(change: PendingChange) {
  if (needsConfirmation(change.assessment)) {
    acknowledged.value = false
    pendingChange.value = change
    return
  }
  // Une suppression est toujours confirmée, par une fenêtre qui nomme l'entrée (#125) ; sans risque pour
  // l'accès, ni avertissement ni case à cocher.
  if (change.kind === 'delete') {
    acknowledged.value = true
    pendingChange.value = change
    return
  }
  await change.run()
}

/** La modification en attente touche l'accès (avertissements, case à cocher) ; sinon, simple suppression. */
const riskful = computed(() => !!pendingChange.value && needsConfirmation(pendingChange.value.assessment))

async function confirmChange() {
  const change = pendingChange.value
  if (!change || !acknowledged.value) return
  confirmPending.value = true
  try {
    if (await change.run()) pendingChange.value = null
  } finally {
    confirmPending.value = false
  }
}

function submitAdd() {
  if (!canAdd.value || !parsed.value.ok) return
  const value: ParsedCidr = parsed.value.value
  const added: AllowEntry = { cidr: value.cidr, expires_at: expiresIso.value }
  const assessment = assessChange(asAllow(entries.value), [...asAllow(entries.value), added], clientIp.value, new Date(), value)
  void guard({
    kind: 'add',
    assessment,
    cidr: value.cidr,
    run: async () => {
      addPending.value = true
      formError.value = null
      try {
        const { data, error } = await api.POST('/ip-allowlist', { body: { cidr: value.cidr, label: labelInput.value.trim(), expires_at: expiresIso.value } })
        if (error || !data) {
          formError.value = t(apiErrorKey(error))
          return false
        }
        toast.add({ title: t('ipAllowlist.added', { cidr: data.cidr }), icon: 'i-material-symbols-check-circle-outline-rounded' })
        cidrInput.value = ''
        labelInput.value = ''
        expiresInput.value = ''
        await load()
        return true
      } catch (e) {
        formError.value = t(apiErrorKey(e))
        return false
      } finally {
        addPending.value = false
      }
    },
  })
}

// Modifier et Supprimer dans le « ⋯ » de l'entrée (#125) : Supprimer jamais en icône seule, en dernier,
// en rouge.
function rowMenu(entry: Entry): MoreMenuItem[] {
  return [
    { label: t('ipAllowlist.edit'), icon: 'i-material-symbols-edit-outline-rounded', test: 'ip-edit', onSelect: () => openEdit(entry) },
    { label: t('ipAllowlist.delete'), icon: 'i-material-symbols-delete-outline-rounded', danger: true, test: 'ip-delete', onSelect: () => askDelete(entry) },
  ]
}

function askDelete(entry: Entry) {
  const after = asAllow(entries.value.filter((e) => e.id !== entry.id))
  void guard({
    kind: 'delete',
    assessment: assessChange(asAllow(entries.value), after, clientIp.value, new Date()),
    cidr: entry.cidr,
    run: async () => {
      try {
        const { error } = await api.DELETE('/ip-allowlist/{id}', { params: { path: { id: entry.id } } })
        if (error) {
          toast.add({ title: t(apiErrorKey(error)), color: 'error' })
          return false
        }
        toast.add({ title: t('ipAllowlist.deleted', { cidr: entry.cidr }), icon: 'i-material-symbols-check-circle-outline-rounded' })
        await load()
        return true
      } catch (e) {
        toast.add({ title: t(apiErrorKey(e)), color: 'error' })
        return false
      }
    },
  })
}

// Modification : libellé et expiration.
const editing = ref<Entry | null>(null)
const editLabel = ref('')
const editExpires = ref('')
const editOpen = computed({
  get: () => editing.value !== null,
  set: (v) => {
    if (!v) editing.value = null
  },
})
const editExpiresIso = computed(() => toIso(editExpires.value))
const editInvalid = computed(() => !editLabel.value.trim() || (!!editExpires.value && (!editExpiresIso.value || new Date(editExpiresIso.value) <= new Date())))
const editError = ref<string | null>(null)

function openEdit(entry: Entry) {
  editing.value = entry
  editLabel.value = entry.label
  editExpires.value = toLocalInput(entry.expires_at)
  editError.value = null
}

function submitEdit() {
  const entry = editing.value
  if (!entry || editInvalid.value) return
  const newExpiry = editExpiresIso.value
  const after = asAllow(entries.value).map((e) => (e.id === entry.id ? { ...e, expires_at: newExpiry } : e))
  void guard({
    kind: 'update',
    assessment: assessChange(asAllow(entries.value), after, clientIp.value, new Date()),
    cidr: entry.cidr,
    run: async () => {
      try {
        const body = newExpiry ? { label: editLabel.value.trim(), expires_at: newExpiry } : { label: editLabel.value.trim(), clear_expiration: true }
        const { error } = await api.PATCH('/ip-allowlist/{id}', { params: { path: { id: entry.id } }, body })
        if (error) {
          editError.value = t(apiErrorKey(error))
          return false
        }
        toast.add({ title: t('ipAllowlist.updated', { cidr: entry.cidr }), icon: 'i-material-symbols-check-circle-outline-rounded' })
        editing.value = null
        await load()
        return true
      } catch (e) {
        editError.value = t(apiErrorKey(e))
        return false
      }
    },
  })
}

const warnings = computed(() => {
  const c = pendingChange.value
  if (!c) return []
  const list: { key: string; tone: 'err' | 'warn'; params?: Record<string, string> }[] = []
  if (c.assessment.locksOut) list.push({ key: 'ipAllowlist.confirm.locksOut', tone: 'err', params: { ip: clientIp.value } })
  if (c.assessment.catchAll) list.push({ key: 'ipAllowlist.confirm.catchAll', tone: 'err', params: { cidr: c.cidr } })
  if (c.assessment.shortensAccessTo) list.push({ key: 'ipAllowlist.confirm.shortens', tone: 'warn', params: { ip: clientIp.value, date: formatDateTime(c.assessment.shortensAccessTo, locale.value) } })
  if (c.assessment.liftsRestriction) list.push({ key: 'ipAllowlist.confirm.lifts', tone: 'warn' })
  return list
})
</script>

<template>
  <SettingsShell>
    <!-- Fonctionnalités de l'organisation (ADR 0026) : lisibles par tout membre, modifiables par
         owner/admin (FeaturesCard). -->
    <FeaturesCard />
    <!-- Accès des agents IA : lisible par tout membre, modifiable par owner/admin (AiAccessCard). -->
    <AiAccessCard />
    <!-- Enregistrement du contenu des sessions terminal (ADR 0024) : lisible par tout membre, modifiable
         par owner/admin (TerminalRecordingCard). -->
    <TerminalRecordingCard />
    <!-- Page publique de téléchargement de l'agent Android (ADR 0027) : owner/admin seulement
         (DownloadPageCard, absente pour les autres rôles). -->
    <DownloadPageCard />
    <div v-if="meStatus === 'success' && !can('manage_ip_allowlist')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('parc.forbidden') }}</div>
    <template v-else>
      <SettingsCard :title="$t('ipAllowlist.title')" :description="$t('ipAllowlist.description')">
        <ErrorState v-if="state === 'error'" compact :title="$t('ipAllowlist.loadError')" :detail="errorText" data-test="load-error" @retry="load" />
        <div v-else-if="state === 'pending'" class="py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
        <template v-else>
          <div class="flex flex-col gap-3 py-4">
            <div
              role="status"
              class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) text-ui"
              :class="access.kind === 'unrestricted' ? 'bg-(--warn-soft)' : access.kind === 'denied' ? 'bg-(--err-soft)' : 'bg-(--ok-soft)'"
              data-test="restriction-status"
            >
              <RmmIcon :name="access.kind === 'unrestricted' ? 'lock-open' : 'lock'" :size="18" :class="access.kind === 'unrestricted' ? 'text-(--warn)' : access.kind === 'denied' ? 'text-(--err)' : 'text-(--ok)'" />
              <span>{{ access.kind === 'unrestricted' ? $t('ipAllowlist.status.unrestricted') : $t('ipAllowlist.status.restricted', { n: entries.length }) }}</span>
            </div>
            <div class="flex items-center gap-2 text-ui text-(--text-2)" data-test="client-ip">
              <RmmIcon name="my-location" :size="16" />
              <span>{{ $t('ipAllowlist.yourIp') }}</span>
              <span class="font-mono text-(--text)">{{ clientIp }}</span>
              <span v-if="access.kind === 'always'" class="rmm-pill bg-(--ok-soft) text-(--ok)">{{ $t('ipAllowlist.access.always') }}</span>
              <span v-else-if="access.kind === 'until'" class="rmm-pill bg-(--warn-soft) text-(--warn)">{{ $t('ipAllowlist.access.until', { date: formatDateTime(access.at, locale) }) }}</span>
              <span v-else-if="access.kind === 'denied'" class="rmm-pill bg-(--err-soft) text-(--err)">{{ $t('ipAllowlist.access.denied') }}</span>
            </div>
          </div>

          <div class="border-t border-(--border)">
            <div v-for="e in entries" :key="e.id" class="flex items-center gap-4 py-3.5 border-b border-(--border) last:border-b-0 flex-wrap" data-test="ip-entry">
              <span class="font-mono text-ui w-[200px] truncate" :class="isExpired(e) ? 'text-(--text-3) line-through' : ''">{{ e.cidr }}</span>
              <div class="flex-1 min-w-[160px] flex flex-col">
                <span class="font-medium truncate">{{ e.label }}</span>
                <span class="text-small text-(--text-3)">{{ $t('ipAllowlist.addedBy', { who: e.created_by, date: formatDateTime(e.created_at, locale) }) }}</span>
              </div>
              <span v-if="isExpired(e)" class="rmm-pill bg-(--surface-2) text-(--text-2)">{{ $t('ipAllowlist.expired') }}</span>
              <span v-else-if="e.expires_at" class="text-ui text-(--text-2)">{{ $t('ipAllowlist.expiresOn', { date: formatDateTime(e.expires_at, locale) }) }}</span>
              <span v-else class="text-ui text-(--text-3)">{{ $t('ipAllowlist.noExpiry') }}</span>
              <RmmMoreMenu :items="rowMenu(e)" :label="t('common.moreNamed', { name: e.cidr })" test="ip-more" trigger-class="size-11 min-[960px]:size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-(--text-2) cursor-pointer hover:bg-(--surface-2)" />
            </div>
            <div v-if="entries.length === 0" class="py-8 text-center text-(--text-2)" data-test="empty">{{ $t('ipAllowlist.empty') }}</div>
          </div>
        </template>
      </SettingsCard>

      <SettingsCard v-if="state === 'success'" :title="$t('ipAllowlist.addTitle')" :description="$t('ipAllowlist.addDescription')">
        <form class="flex flex-col gap-4 py-4" data-test="ip-form" @submit.prevent="submitAdd">
          <div class="grid grid-cols-[repeat(auto-fit,minmax(200px,1fr))] gap-4">
            <label class="flex flex-col gap-1.5">
              <span class="rmm-label">{{ $t('ipAllowlist.fields.cidr') }}</span>
              <input v-model="cidrInput" class="rmm-input font-mono" maxlength="64" :placeholder="$t('ipAllowlist.fields.cidrPlaceholder')" :aria-invalid="!!cidrError" data-test="ip-cidr">
              <span class="text-small" :class="cidrError ? 'text-(--err)' : 'text-(--text-3)'" data-test="ip-cidr-hint">{{ cidrError ?? (parsed.ok && parsed.value.cidr !== cidrInput.trim() ? $t('ipAllowlist.fields.normalized', { cidr: parsed.value.cidr }) : $t('ipAllowlist.fields.cidrHint')) }}</span>
            </label>
            <label class="flex flex-col gap-1.5">
              <span class="rmm-label">{{ $t('ipAllowlist.fields.label') }}</span>
              <input v-model="labelInput" class="rmm-input" maxlength="200" :placeholder="$t('ipAllowlist.fields.labelPlaceholder')" data-test="ip-label">
            </label>
            <label class="flex flex-col gap-1.5">
              <span class="rmm-label">{{ $t('ipAllowlist.fields.expires') }}</span>
              <input v-model="expiresInput" type="datetime-local" class="rmm-input" data-test="ip-expires">
              <span class="text-small" :class="expiresInvalid ? 'text-(--err)' : 'text-(--text-3)'">{{ expiresInvalid ? $t('ipAllowlist.errors.pastExpiry') : $t('ipAllowlist.fields.expiresHint') }}</span>
            </label>
          </div>
          <div v-if="parsed.ok && parsed.value.catchAll" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-ui" data-test="catch-all-warning">
            <RmmIcon name="warning" :size="18" class="text-(--err)" /><span>{{ $t('ipAllowlist.catchAllInline') }}</span>
          </div>
          <FormError :message="formError" />
          <div class="flex justify-end">
            <button type="submit" class="rmm-btn rmm-btn--primary" :disabled="!canAdd || addPending" data-test="ip-add"><RmmIcon name="add" :size="18" />{{ $t('ipAllowlist.add') }}</button>
          </div>
        </form>
      </SettingsCard>

      <SettingsCard :title="$t('ipAllowlist.recovery.title')">
        <div class="flex flex-col gap-2 py-4 text-ui text-(--text-2)" data-test="recovery">
          <p class="m-0">{{ $t('ipAllowlist.recovery.lockout') }}</p>
          <p class="m-0">{{ $t('ipAllowlist.recovery.procedure') }}</p>
          <p class="m-0">{{ $t('ipAllowlist.recovery.advice') }}</p>
        </div>
      </SettingsCard>
    </template>

    <RmmModal
      v-model:open="editOpen"
      icon="edit"
      width="480px"
      :title="$t('ipAllowlist.editTitle', { cidr: editing?.cidr ?? '' })"
      :primary-label="$t('common.save')"
      :primary-disabled="editInvalid"
      @primary="submitEdit"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('ipAllowlist.fields.label') }}</span>
        <input v-model="editLabel" class="rmm-input" maxlength="200" data-test="edit-label">
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('ipAllowlist.fields.expires') }}</span>
        <input v-model="editExpires" type="datetime-local" class="rmm-input" data-test="edit-expires">
        <span class="text-small text-(--text-3)">{{ $t('ipAllowlist.fields.expiresHint') }}</span>
      </label>
      <FormError :message="editError" />
    </RmmModal>

    <RmmModal
      v-model:open="confirmOpen"
      icon="gpp-maybe"
      danger
      width="520px"
      :title="$t(`ipAllowlist.confirm.title.${pendingChange?.kind ?? 'add'}`, { cidr: pendingChange?.cidr ?? '' })"
      :description="riskful ? $t('ipAllowlist.confirm.description') : $t('ipAllowlist.confirm.plainDelete')"
      :primary-label="$t('ipAllowlist.confirm.submit')"
      :primary-disabled="!acknowledged || confirmPending"
      @primary="confirmChange"
    >
      <div v-for="w in warnings" :key="w.key" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) text-ui" :class="w.tone === 'err' ? 'bg-(--err-soft)' : 'bg-(--warn-soft)'" :data-test="`warning-${w.key.split('.').pop()}`">
        <RmmIcon name="warning" :size="18" :class="w.tone === 'err' ? 'text-(--err)' : 'text-(--warn)'" />
        <span>{{ $t(w.key, w.params ?? {}) }}</span>
      </div>
      <p v-if="riskful" class="m-0 text-ui text-(--text-2)">{{ $t('ipAllowlist.recovery.procedure') }}</p>
      <label v-if="riskful" class="flex items-start gap-2.5 text-ui cursor-pointer">
        <input v-model="acknowledged" type="checkbox" class="mt-0.5 accent-(--err)" data-test="acknowledge">
        <span>{{ $t('ipAllowlist.confirm.acknowledge') }}</span>
      </label>
    </RmmModal>
  </SettingsShell>
</template>
