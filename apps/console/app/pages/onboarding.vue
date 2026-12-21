<script setup lang="ts">
// Onboarding d'une structure (issue #253) : SIREN ou SIRET vérifié au registre, usage déclaré (parc
// interne ou parc de clients), contrat signé électroniquement ; l'organisation n'est créée qu'après la
// signature. Aucun écran dans la maquette : assistant à étapes (RmmStepper) et cartes de la console.
//
// Pendant la signature, l'état est relu toutes les 5 secondes (le serveur interroge le prestataire) ; le
// signataire signe dans un nouvel onglet, sur la page du prestataire.
//
// Hors de France (issue #263, ADR 0037) : pays choisi en premier (France par défaut, parcours inchangé) ;
// vérification automatique quand le fournisseur du pays est actif (VIES, Companies House), sinon
// déclaration revue par un administrateur de l'instance. Le statut de vérification est affiché à chaque étape.
import { normalizeCompanyNumber, parseCompanyNumber } from '#shared/company-number'
import { COUNTRY_CODES, displayForeignId, foreignIdKind, FRENCH_DROM, isEuCountry, normalizeDeclaredId, normalizeForeignId, type ForeignIdKind } from '#shared/foreign-company'

interface Company {
  siren: string
  siret: string | null
  name: string
  legalCategory: string | null
  activityCode: string | null
  address: string | null
  postalCode: string | null
  city: string | null
  partialDiffusion: boolean
  country?: string
  idKind?: ForeignIdKind
  companyId?: string
  source?: 'vies' | 'companies_house' | 'declared'
  autoCheck?: 'disabled' | 'unavailable' | 'not_found' | 'no_name' | 'none' | 'other_id'
}
type Verification = 'verified' | 'pending_review' | 'rejected'
type Status = 'draft' | 'sending' | 'signing' | 'cancelling' | 'completing' | 'completed' | 'declined' | 'failed'
interface Onboarding {
  id: string
  status: Status
  company: Company
  usage: 'internal' | 'msp' | null
  signer: { firstName: string; lastName: string; email: string; title: string | null } | null
  templateVersion: string | null
  contractSha256: string | null
  signedSha256: string | null
  organizationId: string | null
  signingUrl: string | null
  country: string
  verification: Verification
  reviewNote: string | null
  reviewedAt: string | null
}

const { t, locale } = useI18n()
const toast = useToast()
const { user, switchOrganization } = useConsole()

useBreadcrumbs(['onboarding.title'])
useHead({ title: () => t('onboarding.title') })

const enabled = ref<boolean | null>(null)
// Signature indisponible : drapeau éteint (défaut) ou clés absentes (le serveur le dit, jamais d'écran cassé).
const unavailableReason = ref<'disabled' | 'keys_missing'>('disabled')
const loadError = ref(false)
const current = ref<Onboarding | null>(null)
const restarting = ref(false)

const steps = computed(() => [t('onboarding.steps.company'), t('onboarding.steps.usage'), t('onboarding.steps.contract'), t('onboarding.steps.done')])
const step = computed(() => {
  const o = current.value
  if (!o || restarting.value) return 0
  if (o.status === 'completed') return 3
  if (o.status === 'draft' && !o.usage) return 1
  return 2
})

// Tant que le contrat n'est pas envoyé, les étapes précédentes se rouvrent d'un clic.
const reachable = computed(() => (current.value?.status === 'draft' && !restarting.value ? step.value : undefined))
function selectStep(index: number) {
  if (!current.value || current.value.status !== 'draft') return
  if (index === 0) restart()
  else if (index === 1) current.value.usage = null
}

function errorCode(error: unknown): string | undefined {
  return (error as { data?: { data?: { code?: string } } })?.data?.data?.code
}

function errorMessage(error: unknown): string {
  const code = errorCode(error)
  const known = [
    'COMPANY_INVALID_NUMBER', 'COMPANY_NOT_FOUND', 'COMPANY_INACTIVE', 'COMPANY_RATE_LIMITED', 'COMPANY_UNAVAILABLE', 'COMPANY_COUNTRY_INVALID', 'COMPANY_NEEDS_DECLARATION',
    'VERIFICATION_PENDING', 'VERIFICATION_REJECTED', 'FOREIGN_CONTRACT_DISABLED',
    'ESIGN_UNAVAILABLE', 'ESIGN_DISABLED', 'CANCEL_LIMIT', 'CANCEL_UNSUPPORTED', 'IN_PROGRESS', 'INVALID_STATE', 'INVALID_INPUT', 'EMAIL_NOT_VERIFIED', 'IMPERSONATION_FORBIDDEN',
    'SIGNATURE_LIMIT', 'RATE_LIMITED', 'AI_SESSION_OPEN', 'AI_SESSION_STATE_UNAVAILABLE',
  ]
  return code && known.includes(code) ? t(`onboarding.errors.${code}`) : t('errors.generic')
}

async function load() {
  loadError.value = false
  try {
    const res = await $fetch<{ enabled: boolean; reason?: 'disabled' | 'keys_missing'; onboardings: Onboarding[]; foreign?: ForeignAvailability }>('/api/console/onboarding')
    enabled.value = res.enabled
    foreign.value = res.foreign ?? { vies: false, companiesHouse: false, contract: false }
    unavailableReason.value = res.reason ?? 'disabled'
    const latest = res.onboardings[0] ?? null
    current.value = latest && latest.status !== 'declined' && latest.status !== 'failed' ? latest : null
    lastEnded.value = latest && (latest.status === 'declined' || latest.status === 'failed') ? latest.status : null
    if (current.value && ['sending', 'signing', 'completing'].includes(current.value.status)) await refresh()
  } catch {
    loadError.value = true
  }
}
const lastEnded = ref<'declined' | 'failed' | null>(null)

// Étape 1 : structure.
interface ForeignAvailability {
  vies: boolean
  companiesHouse: boolean
  contract: boolean
}
const foreign = ref<ForeignAvailability>({ vies: false, companiesHouse: false, contract: false })
const country = ref('FR')
const isFrance = computed(() => country.value === 'FR')
const idKind = computed(() => foreignIdKind(country.value))
// Vérification automatique possible pour ce pays (fournisseur actif) ; sinon, déclaration.
const autoAvailable = computed(() => (isEuCountry(country.value) && foreign.value.vies) || (country.value === 'GB' && foreign.value.companiesHouse))
const declaring = ref(false)
const declared = reactive({ name: '', address: '', postalCode: '', city: '' })

// France en tête, puis les pays par nom dans la langue de l'écran.
const countryOptions = computed(() => {
  const names = new Intl.DisplayNames([locale.value], { type: 'region', fallback: 'code' })
  // Les DROM sont la France (parcours SIREN/SIRET) : absents de la liste.
  const others = COUNTRY_CODES.filter((c) => c !== 'FR' && !(FRENCH_DROM as readonly string[]).includes(c)).map((c) => ({ value: c, label: names.of(c) ?? c }))
  others.sort((a, b) => a.label.localeCompare(b.label, locale.value))
  return [{ value: 'FR', label: names.of('FR') ?? 'France' }, ...others]
})
function countryName(code: string): string {
  return new Intl.DisplayNames([locale.value], { type: 'region', fallback: 'code' }).of(code) ?? code
}

const number = ref('')
const numberValid = computed(() => {
  if (isFrance.value) return parseCompanyNumber(number.value) !== null
  // Déclaration : la forme du pays, ou un numéro d'immatriculation libre (entreprise sans TVA…).
  return declaring.value ? normalizeDeclaredId(country.value, number.value) !== null : normalizeForeignId(country.value, number.value) !== null
})
const numberTouched = computed(() => (isFrance.value ? normalizeCompanyNumber(number.value).length >= 9 : number.value.trim().length >= 2))
const declaredValid = computed(() => numberValid.value && !!declared.name.trim() && !!declared.address.trim() && !!declared.city.trim())
const preview = ref<Company | null>(null)
const busy = ref<string | null>(null)
const error = ref<string | null>(null)
// Échec de la vérification automatique : la déclaration est proposée.
const canDeclare = ref(false)

watch(country, () => {
  number.value = ''
  preview.value = null
  error.value = null
  canDeclare.value = false
  declaring.value = !isFrance.value && !autoAvailable.value
})

async function lookup() {
  if (!numberValid.value) return
  busy.value = 'lookup'
  error.value = null
  preview.value = null
  canDeclare.value = false
  try {
    const record = await $fetch<Company>('/api/console/onboarding/lookup', { method: 'POST', body: isFrance.value ? { number: number.value } : { country: country.value, number: number.value } })
    if (!isFrance.value && !record.name) {
      // Numéro valide, raison sociale non publiée (VIES) : la structure la déclare.
      error.value = t('onboarding.errors.COMPANY_NEEDS_DECLARATION')
      declaring.value = true
      return
    }
    preview.value = record
  } catch (e) {
    error.value = errorMessage(e)
    canDeclare.value = !isFrance.value && ['COMPANY_NOT_FOUND', 'COMPANY_UNAVAILABLE', 'COMPANY_RATE_LIMITED'].includes(errorCode(e) ?? '')
  } finally {
    busy.value = null
  }
}

async function start() {
  busy.value = 'start'
  error.value = null
  try {
    const body = isFrance.value
      ? { number: number.value, locale: locale.value }
      : declaring.value
        ? { country: country.value, declared: { ...declared, number: number.value }, locale: locale.value }
        : { country: country.value, number: number.value, locale: locale.value }
    current.value = await $fetch<Onboarding>('/api/console/onboarding', { method: 'POST', body })
    restarting.value = false
    lastEnded.value = null
    preview.value = null
  } catch (e) {
    error.value = errorMessage(e)
  } finally {
    busy.value = null
  }
}

// Étape 2 : usage.
const usage = ref<'internal' | 'msp' | null>(null)
// Retour depuis le contrat : l'usage déjà choisi reste coché.
watch(
  () => current.value?.usage,
  (value) => {
    if (value) usage.value = value
  },
  { immediate: true },
)
async function saveUsage() {
  if (!current.value || !usage.value) return
  busy.value = 'usage'
  error.value = null
  try {
    current.value = await $fetch<Onboarding>(`/api/console/onboarding/${current.value.id}/usage`, { method: 'POST', body: { usage: usage.value } })
  } catch (e) {
    error.value = errorMessage(e)
  } finally {
    busy.value = null
  }
}

// Étape 3 : contrat.
const signer = reactive({ firstName: '', lastName: '', email: '', title: '' })
watch(
  user,
  (u) => {
    if (!u || signer.email) return
    const [first, ...rest] = (u.name ?? '').trim().split(/\s+/)
    signer.firstName = first ?? ''
    signer.lastName = rest.join(' ')
    signer.email = u.email ?? ''
  },
  { immediate: true },
)
const signerValid = computed(() => signer.firstName.trim() && signer.lastName.trim() && /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(signer.email.trim()))

async function sendContract() {
  if (!current.value || !signerValid.value) return
  busy.value = 'contract'
  error.value = null
  try {
    current.value = await $fetch<Onboarding>(`/api/console/onboarding/${current.value.id}/contract`, { method: 'POST', body: { signer: { ...signer }, locale: locale.value } })
  } catch (e) {
    error.value = errorMessage(e)
  } finally {
    busy.value = null
  }
}

// Mauvais signataire : la demande est annulée chez le prestataire, puis l'étape Contrat se rouvre.
async function cancelContract() {
  if (!current.value || current.value.status !== 'signing') return
  if (!window.confirm(t('onboarding.contract.cancelConfirm', { email: current.value.signer?.email ?? '' }))) return
  busy.value = 'cancel'
  error.value = null
  try {
    current.value = await $fetch<Onboarding>(`/api/console/onboarding/${current.value.id}/cancel`, { method: 'POST' })
    toast.add({ title: t('onboarding.contract.cancelled'), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch (e) {
    error.value = errorMessage(e)
  } finally {
    busy.value = null
  }
}

function openSigning() {
  const url = current.value?.signingUrl
  if (url && url.startsWith('https://')) window.open(url, '_blank', 'noopener')
}

async function refresh() {
  if (!current.value) return
  try {
    const next = await $fetch<Onboarding>(`/api/console/onboarding/${current.value.id}`)
    if (next.status === 'declined' || next.status === 'failed') {
      lastEnded.value = next.status
      current.value = null
      return
    }
    if (next.status === 'completed' && current.value.status !== 'completed') {
      toast.add({ title: t('onboarding.done.toast', { name: next.company.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    }
    current.value = next
  } catch {
    // Relu au prochain passage : une panne passagère du prestataire ne casse pas l'écran.
  }
}

let timer: ReturnType<typeof setInterval> | null = null
watch(
  () => current.value?.status,
  (status) => {
    if (timer) clearInterval(timer)
    timer = status && ['sending', 'signing', 'completing'].includes(status) ? setInterval(() => void refresh(), 5000) : null
  },
)
onBeforeUnmount(() => {
  if (timer) clearInterval(timer)
})

// Étape 4 : organisation activée.
async function openOrganization() {
  const id = current.value?.organizationId
  if (!id) return
  await switchOrganization(id)
  await navigateTo('/')
}

function restart() {
  restarting.value = true
  lastEnded.value = null
  number.value = ''
  preview.value = null
  error.value = null
  canDeclare.value = false
  declaring.value = !isFrance.value && !autoAvailable.value
}

// Statut de vérification hors de France, et contrat possible ou non.
const verificationLabel = computed(() => {
  const o = current.value
  if (!o || !o.country || o.country === 'FR') return null
  if (o.verification === 'verified') return o.company.source === 'declared' ? 'reviewed' : 'auto'
  return o.verification === 'pending_review' ? 'pending' : 'rejected'
})
const contractBlocked = computed<string | null>(() => {
  const o = current.value
  if (!o || !o.country || o.country === 'FR') return null
  if (o.verification === 'pending_review') return 'pending'
  if (o.verification === 'rejected') return 'rejected'
  return foreign.value.contract ? null : 'foreignClosed'
})
function companyIdLabel(c: Company): string {
  return c.country && c.idKind && c.companyId ? displayForeignId(c.country, c.idKind, c.companyId) : c.siren
}

function documentUrl(kind: 'contract' | 'signed' | 'audit') {
  return current.value ? `/api/console/onboarding/${current.value.id}/documents/${kind}` : '#'
}

onMounted(load)
</script>

<template>
  <div class="max-w-3xl mx-auto flex flex-col gap-6" data-test="onboarding">
    <header class="flex flex-col gap-1">
      <h1 class="rmm-h1">{{ $t('onboarding.title') }}</h1>
      <p class="text-(--text-2)">{{ $t('onboarding.subtitle') }}</p>
    </header>

    <ErrorState v-if="loadError" :title="$t('onboarding.loadError')" @retry="load" />
    <div v-else-if="enabled === false" class="rmm-card px-5 py-12 text-center text-(--text-2)" data-test="onboarding-disabled">{{ unavailableReason === 'keys_missing' ? $t('onboarding.keysMissing') : $t('onboarding.disabled') }}</div>
    <template v-else-if="enabled">
      <RmmStepper :steps="steps" :current="step" :reachable="reachable" @select="selectStep" />

      <div v-if="lastEnded && !current" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="onboarding-ended">
        <RmmIcon name="info" :size="18" /><span>{{ $t(`onboarding.ended.${lastEnded}`) }}</span>
      </div>

      <!-- Étape 1 : structure -->
      <section v-if="step === 0" class="rmm-card p-5 flex flex-col gap-4">
        <h2 class="font-semibold">{{ $t('onboarding.company.title') }}</h2>
        <label class="flex flex-col gap-1.5 max-w-sm">
          <span class="rmm-label">{{ $t('onboarding.company.country') }}</span>
          <select v-model="country" class="rmm-input" autocomplete="country" data-test="company-country">
            <option v-for="c in countryOptions" :key="c.value" :value="c.value">{{ c.label }}</option>
          </select>
        </label>
        <p class="text-(--text-2) text-ui">{{ isFrance ? $t('onboarding.company.description') : declaring ? $t('onboarding.foreign.declareDescription') : $t(`onboarding.foreign.description.${idKind}`) }}</p>
        <div v-if="!isFrance && !autoAvailable" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="foreign-manual">
          <RmmIcon name="info" :size="18" /><span>{{ $t('onboarding.foreign.manualOnly') }}</span>
        </div>
        <!-- Déclaration (hors de France) : revue par un administrateur de l'instance. -->
        <form v-if="!isFrance && declaring" class="grid grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-4" data-test="foreign-declare" @submit.prevent="start">
          <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t(`onboarding.foreign.declaredIdLabel.${idKind}`) }}</span><input v-model="number" class="rmm-input font-mono" autocomplete="off" :aria-invalid="numberTouched && !numberValid" aria-describedby="declared-number-error" data-test="company-number"></label>
          <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t('onboarding.company.name') }}</span><input v-model="declared.name" class="rmm-input" autocomplete="organization" data-test="declared-name"></label>
          <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t('onboarding.company.address') }}</span><input v-model="declared.address" class="rmm-input" autocomplete="street-address" data-test="declared-address"></label>
          <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t('onboarding.foreign.postalCode') }}</span><input v-model="declared.postalCode" class="rmm-input" autocomplete="postal-code" data-test="declared-postal"></label>
          <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t('onboarding.foreign.city') }}</span><input v-model="declared.city" class="rmm-input" autocomplete="address-level2" data-test="declared-city"></label>
          <FieldError id="declared-number-error" class="col-span-full" :message="numberTouched && !numberValid ? $t('onboarding.foreign.invalid') : null" />
          <FormError class="col-span-full" :message="error" />
          <div class="col-span-full flex justify-between gap-2.5">
            <button v-if="autoAvailable" type="button" class="rmm-btn" :disabled="busy !== null" @click="declaring = false">{{ $t('onboarding.back') }}</button>
            <span v-else />
            <button type="submit" class="rmm-btn rmm-btn--primary" :disabled="!declaredValid || busy !== null" data-test="declare-submit">{{ $t('onboarding.foreign.declare') }}</button>
          </div>
        </form>
        <form v-else class="flex flex-wrap items-end gap-3" @submit.prevent="lookup">
          <label class="flex flex-col gap-1.5 flex-1 min-w-[220px]">
            <span class="rmm-label">{{ isFrance ? $t('onboarding.company.number') : $t(`onboarding.foreign.idLabel.${idKind}`) }}</span>
            <input v-model="number" class="rmm-input font-mono" :inputmode="isFrance ? 'numeric' : 'text'" autocomplete="off" :aria-invalid="numberTouched && !numberValid" aria-describedby="company-number-error" data-test="company-number">
          </label>
          <button type="submit" class="rmm-btn" :disabled="!numberValid || busy !== null">{{ $t('onboarding.company.verify') }}</button>
        </form>
        <template v-if="isFrance || !declaring">
          <FieldError id="company-number-error" :message="numberTouched && !numberValid ? (isFrance ? $t('onboarding.company.invalid') : $t('onboarding.foreign.invalid')) : null" />
          <dl v-if="preview" class="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-2 text-ui" data-test="company-preview">
            <dt class="text-(--text-2)">{{ $t('onboarding.company.name') }}</dt><dd class="font-semibold">{{ preview.name }}</dd>
            <template v-if="preview.country && preview.idKind">
              <dt class="text-(--text-2)">{{ $t('onboarding.company.country') }}</dt><dd>{{ countryName(preview.country) }}</dd>
              <dt class="text-(--text-2)">{{ $t(`onboarding.foreign.idLabel.${preview.idKind}`) }}</dt><dd class="font-mono">{{ companyIdLabel(preview) }}</dd>
            </template>
            <template v-else>
              <dt class="text-(--text-2)">{{ $t('onboarding.company.siren') }}</dt><dd class="font-mono">{{ preview.siren }}</dd>
              <template v-if="preview.siret"><dt class="text-(--text-2)">{{ $t('onboarding.company.siret') }}</dt><dd class="font-mono">{{ preview.siret }}</dd></template>
            </template>
            <dt class="text-(--text-2)">{{ $t('onboarding.company.address') }}</dt>
            <dd>{{ preview.partialDiffusion ? $t('onboarding.company.partial') : [preview.address, [preview.postalCode, preview.city].filter(Boolean).join(' ')].filter(Boolean).join(', ') || '—' }}</dd>
            <template v-if="preview.activityCode && !preview.country"><dt class="text-(--text-2)">{{ $t('onboarding.company.activity') }}</dt><dd class="font-mono">{{ preview.activityCode }}</dd></template>
            <template v-if="preview.source && preview.source !== 'declared'"><dt class="text-(--text-2)">{{ $t('onboarding.foreign.sourceLabel') }}</dt><dd>{{ $t(`onboarding.foreign.source.${preview.source}`) }}</dd></template>
          </dl>
          <FormError :message="error" />
          <div v-if="canDeclare" class="flex justify-end">
            <button type="button" class="rmm-btn" data-test="declare-open" @click="declaring = true">{{ $t('onboarding.foreign.declareInstead') }}</button>
          </div>
        </template>
        <div v-if="preview" class="flex justify-end">
          <button type="button" class="rmm-btn rmm-btn--primary" :disabled="busy !== null" data-test="company-confirm" @click="start">{{ $t('onboarding.company.confirm') }}</button>
        </div>
      </section>

      <!-- Étape 2 : usage -->
      <section v-else-if="step === 1" class="rmm-card p-5 flex flex-col gap-4">
        <h2 class="font-semibold">{{ $t('onboarding.usage.title', { name: current?.company.name ?? '' }) }}</h2>
        <div v-if="verificationLabel" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) text-ui" :class="verificationLabel === 'rejected' ? 'bg-(--err-soft)' : verificationLabel === 'pending' ? 'bg-(--warn-soft)' : 'bg-(--accent-soft)'" data-test="verification-status">
          <RmmIcon :name="verificationLabel === 'rejected' ? 'error' : verificationLabel === 'pending' ? 'schedule' : 'verified'" :size="18" />
          <span>{{ $t(`onboarding.foreign.status.${verificationLabel}`) }}<template v-if="verificationLabel === 'rejected' && current?.reviewNote"> — {{ current.reviewNote }}</template></span>
        </div>
        <div class="grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))] gap-3" role="radiogroup">
          <label v-for="u in (['internal', 'msp'] as const)" :key="u" class="rmm-card p-4 flex gap-3 cursor-pointer" :class="usage === u ? 'border-(--accent)!' : ''" :data-test="`usage-${u}`">
            <input v-model="usage" type="radio" name="usage" :value="u" class="mt-1">
            <span class="flex flex-col gap-1">
              <span class="font-semibold">{{ $t(`onboarding.usage.${u}.label`) }}</span>
              <span class="text-(--text-2) text-ui">{{ $t(`onboarding.usage.${u}.description`) }}</span>
            </span>
          </label>
        </div>
        <FormError :message="error" />
        <div class="flex justify-between gap-2.5">
          <button type="button" class="rmm-btn" :disabled="busy !== null" data-test="company-change" @click="restart">{{ $t('onboarding.company.change') }}</button>
          <button type="button" class="rmm-btn rmm-btn--primary" :disabled="!usage || busy !== null" data-test="usage-save" @click="saveUsage">{{ $t('onboarding.next') }}</button>
        </div>
      </section>

      <!-- Étape 3 : contrat -->
      <section v-else-if="step === 2 && current" class="rmm-card p-5 flex flex-col gap-4">
        <h2 class="font-semibold">{{ $t('onboarding.contract.title') }}</h2>
        <div class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui">
          <RmmIcon name="warning" :size="18" /><span>{{ $t('onboarding.contract.draftNotice') }}</span>
        </div>
        <div v-if="verificationLabel" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) text-ui" :class="verificationLabel === 'rejected' ? 'bg-(--err-soft)' : verificationLabel === 'pending' ? 'bg-(--warn-soft)' : 'bg-(--accent-soft)'" data-test="verification-status">
          <RmmIcon :name="verificationLabel === 'rejected' ? 'error' : verificationLabel === 'pending' ? 'schedule' : 'verified'" :size="18" />
          <span>{{ $t(`onboarding.foreign.status.${verificationLabel}`) }}<template v-if="verificationLabel === 'rejected' && current.reviewNote"> — {{ current.reviewNote }}</template></span>
        </div>
        <template v-if="current.status === 'draft' && contractBlocked">
          <p class="text-ui" data-test="contract-blocked">{{ $t(`onboarding.foreign.contractBlocked.${contractBlocked}`) }}</p>
          <div class="flex justify-between gap-2.5">
            <button type="button" class="rmm-btn" :disabled="busy !== null" @click="current.usage = null">{{ $t('onboarding.back') }}</button>
            <button v-if="contractBlocked === 'rejected'" type="button" class="rmm-btn rmm-btn--primary" @click="restart">{{ $t('onboarding.company.change') }}</button>
          </div>
        </template>
        <template v-else-if="current.status === 'draft'">
          <p class="text-(--text-2) text-ui">{{ $t('onboarding.contract.description') }}</p>
          <div class="grid grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-4">
            <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t('onboarding.contract.firstName') }}</span><input v-model="signer.firstName" class="rmm-input" autocomplete="given-name" data-test="signer-first"></label>
            <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t('onboarding.contract.lastName') }}</span><input v-model="signer.lastName" class="rmm-input" autocomplete="family-name" data-test="signer-last"></label>
            <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t('onboarding.contract.email') }}</span><input v-model="signer.email" type="email" class="rmm-input" autocomplete="email" data-test="signer-email"></label>
            <label class="flex flex-col gap-1.5"><span class="rmm-label">{{ $t('onboarding.contract.role') }}</span><input v-model="signer.title" class="rmm-input" autocomplete="organization-title" data-test="signer-title"></label>
          </div>
          <p class="text-small text-(--text-3)">{{ $t('onboarding.contract.namesHint') }}</p>
          <FormError :message="error" />
          <div class="flex justify-between gap-2.5">
            <button type="button" class="rmm-btn" :disabled="busy !== null" @click="current.usage = null">{{ $t('onboarding.back') }}</button>
            <button type="button" class="rmm-btn rmm-btn--primary" :disabled="!signerValid || busy !== null" data-test="contract-send" @click="sendContract">{{ $t('onboarding.contract.send') }}</button>
          </div>
        </template>
        <template v-else>
          <p class="text-ui" data-test="contract-status">{{ $t(`onboarding.contract.status.${current.status === 'sending' || current.status === 'completing' ? current.status : 'signing'}`, { email: current.signer?.email ?? '' }) }}</p>
          <div class="flex flex-wrap justify-between gap-2.5">
            <a class="rmm-btn" :href="documentUrl('contract')" data-test="contract-download">{{ $t('onboarding.contract.download') }}</a>
            <button type="button" class="rmm-btn rmm-btn--primary" :disabled="!current.signingUrl" data-test="contract-sign" @click="openSigning">{{ $t('onboarding.contract.sign') }}</button>
          </div>
          <p class="text-small text-(--text-3)">{{ $t('onboarding.contract.waiting') }}</p>
          <FormError :message="error" />
          <div v-if="current.status === 'signing'">
            <button type="button" class="rmm-btn" :disabled="busy !== null" data-test="contract-cancel" @click="cancelContract">{{ $t('onboarding.contract.cancel') }}</button>
          </div>
        </template>
      </section>

      <!-- Étape 4 : organisation activée -->
      <section v-else-if="step === 3 && current" class="rmm-card p-5 flex flex-col gap-4" data-test="onboarding-done">
        <h2 class="font-semibold">{{ $t('onboarding.done.title', { name: current.company.name }) }}</h2>
        <p class="text-(--text-2) text-ui">{{ $t(`onboarding.done.${current.usage === 'msp' ? 'msp' : 'internal'}`) }}</p>
        <div class="flex flex-wrap gap-2.5">
          <a class="rmm-btn" :href="documentUrl('signed')">{{ $t('onboarding.done.signed') }}</a>
          <a class="rmm-btn" :href="documentUrl('audit')">{{ $t('onboarding.done.audit') }}</a>
        </div>
        <div class="flex justify-between gap-2.5">
          <button type="button" class="rmm-btn" @click="restart">{{ $t('onboarding.done.another') }}</button>
          <button type="button" class="rmm-btn rmm-btn--primary" data-test="open-organization" @click="openOrganization">{{ $t('onboarding.done.open') }}</button>
        </div>
      </section>
    </template>
  </div>
</template>
