<script setup lang="ts">
// Paramètres › Organisation › Facturation (lot 12, CDC §11.3). Aucun écran de facturation dans la
// maquette (écart E21) : cartes et lignes de Paramètres, pastilles d'état, boîtes de confirmation.
//
// - Visible seulement si le serveur répond (Stripe configuré, droit `billing:manage`) ; sinon renvoi
//   vers « Général ». Ce renvoi ne suit QU'un refus du serveur (401, 403, 404) : au chargement complet de
//   la page (lien direct, retour de Stripe), l'organisation active n'est pas encore connue et l'écran
//   attend (`idle`), sans conclure.
// - L'aperçu est rechargé à chaque ouverture de l'écran : un changement fait chez Stripe (paiement,
//   portail client) est visible au retour.
// - Un seul abonnement par organisation : choisir une autre offre MODIFIE l'abonnement en cours.
// - Le paiement, les moyens de paiement et les factures sont chez Stripe (paiement et portail client).
// - Aucune fonction n'est réservée à une offre (N6). Formule : « Logiciel libre auto-hébergé ; hébergement et prestations de support éventuels selon l'offre et la commande » (décision mise à jour par Killian le 19/12/2026, canal Palmi).
import type { BillingPlanView, BillingSubscriptionView } from '~/composables/useBilling'
import { authClient } from '~/utils/auth-client'
import { billingErrorKey, externalRedirect, isLive, nextMilestone, statusKey, statusTone } from '~/utils/billing'
import { formatDate } from '~/utils/parc-format'

const { t, locale } = useI18n()
const toast = useToast()
const route = useRoute()
const router = useRouter()
const { overview, state, reload } = useBilling()

useBreadcrumbs(['nav.settings', 'settings.nav.billing'])
useHead({ title: () => t('settings.nav.billing') })

watch(
  state,
  (s) => {
    if (s === 'unavailable') void navigateTo('/settings/organization', { replace: true })
  },
  { immediate: true },
)

const subscription = computed<BillingSubscriptionView | null>(() => overview.value?.subscription ?? null)
const live = computed(() => isLive(subscription.value))
const milestone = computed(() => (subscription.value && live.value ? nextMilestone(subscription.value) : null))
const pendingCancel = computed(() => milestone.value?.kind === 'cancels')
const anyAnnual = computed(() => (overview.value?.plans ?? []).some((p) => p.annual))
const annual = ref(false)

const busy = ref<string | null>(null)
const error = ref<string | null>(null)

const returnPath = '/settings/billing'

async function call(action: string, path: string, body: Record<string, unknown>): Promise<boolean> {
  const org = overview.value?.organizationId
  if (!org) return false
  busy.value = action
  error.value = null
  try {
    const { data, error: err } = await authClient.$fetch<{ url?: string }>(path, {
      method: 'POST',
      body: { ...body, customerType: 'organization', referenceId: org, disableRedirect: true },
    })
    if (err) {
      error.value = t(billingErrorKey(err as { code?: string; status?: number; message?: string }))
      return false
    }
    const target = externalRedirect(data?.url, window.location.origin)
    if (target) {
      window.location.assign(target)
      return true
    }
    await reload()
    return true
  } catch {
    error.value = t('errors.generic')
    return false
  } finally {
    busy.value = null
  }
}

// Souscription ou changement d'offre (confirmé : il modifie l'abonnement en cours, au prorata).
const changing = ref<BillingPlanView | null>(null)
const changeOpen = computed({
  get: () => changing.value !== null,
  set: (v) => {
    if (!v) changing.value = null
  },
})

function choose(plan: BillingPlanView) {
  if (live.value) {
    changing.value = plan
    return
  }
  void subscribe(plan)
}

async function subscribe(plan: BillingPlanView) {
  const ok = await call(`plan:${plan.name}`, '/subscription/upgrade', {
    plan: plan.name,
    annual: plan.annual && annual.value,
    successUrl: `${returnPath}?checkout=success`,
    cancelUrl: returnPath,
    returnUrl: returnPath,
  })
  if (ok && live.value) toast.add({ title: t('billing.changed', { plan: plan.label }), icon: 'i-material-symbols-check-circle-outline-rounded' })
}

async function confirmChange() {
  const plan = changing.value
  if (!plan) return
  if (await subscribe(plan).then(() => !error.value)) changing.value = null
}

const portal = () => call('portal', '/subscription/billing-portal', { returnUrl: returnPath, locale: locale.value })

const cancelOpen = ref(false)
async function confirmCancel() {
  if (await call('cancel', '/subscription/cancel', { returnUrl: returnPath })) cancelOpen.value = false
}

async function restore() {
  if (await call('restore', '/subscription/restore', {})) toast.add({ title: t('billing.restored'), icon: 'i-material-symbols-check-circle-outline-rounded' })
}

// Retour sur l'écran (navigation dans la console, page restaurée par le navigateur) : l'aperçu gardé en
// mémoire peut dater d'avant un changement fait chez Stripe. S'il n'y en a pas, le chargement est en
// cours (ou attend l'organisation active) : rien à relancer.
function refresh() {
  if (state.value === 'available') void reload()
}

function onPageShow(event: PageTransitionEvent) {
  if (event.persisted) refresh()
}

onMounted(() => {
  refresh()
  window.addEventListener('pageshow', onPageShow)
  if (route.query.checkout === 'success') {
    toast.add({ title: t('billing.checkoutDone'), icon: 'i-material-symbols-check-circle-outline-rounded' })
    // Une seule confirmation : un rechargement de la page ne la réaffiche pas.
    void router.replace({ query: Object.fromEntries(Object.entries(route.query).filter(([key]) => key !== 'checkout')) })
  }
})

onBeforeUnmount(() => window.removeEventListener('pageshow', onPageShow))
</script>

<template>
  <SettingsShell>
    <div v-if="state === 'pending' || state === 'idle'" class="rmm-card px-5 py-16 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('billing.loadError')" data-test="billing-error" @retry="reload" />
    <template v-else-if="state === 'available' && overview">
      <SettingsCard v-if="overview.internal" :title="$t('billing.title')" :description="$t('billing.description')">
        <SettingsRow first icon="verified" :label="$t('billing.internal.title')" :description="$t('billing.internal.description')" data-test="billing-internal" />
      </SettingsCard>

      <template v-else>
        <SettingsCard :title="$t('billing.subscription.title')" :description="$t('billing.description')" data-test="billing-subscription">
          <template v-if="subscription && live">
            <SettingsRow first icon="workspace-premium" :label="subscription.label" :description="$t('billing.subscription.plan')">
              <template #badge>
                <span class="rmm-pill" :class="statusTone(subscription.status).cls" data-test="billing-status">
                  <RmmIcon :name="statusTone(subscription.status).icon" :size="14" />{{ $t(statusKey(subscription.status)) }}
                </span>
              </template>
            </SettingsRow>
            <SettingsRow
              icon="group"
              :label="$t('billing.subscription.seats', { n: subscription.seats ?? overview.memberCount })"
              :description="subscription.perSeat ? $t('billing.subscription.seatsSynced', { members: overview.memberCount }) : $t('billing.subscription.seatsFlat')"
              data-test="billing-seats"
            />
            <SettingsRow
              v-if="milestone"
              icon="event"
              :label="$t(`billing.milestone.${milestone.kind}`, { date: formatDate(milestone.date, locale) })"
              :description="subscription.billingInterval === 'year' ? $t('billing.interval.year') : $t('billing.interval.month')"
              data-test="billing-milestone"
            />
            <SettingsRow icon="receipt-long" :label="$t('billing.portal.title')" :description="$t('billing.portal.description')">
              <button type="button" class="rmm-btn h-9!" :disabled="!!busy" data-test="billing-portal" @click="portal">
                <RmmIcon name="open-in-new" :size="16" />{{ $t('billing.portal.open') }}
              </button>
            </SettingsRow>
            <SettingsRow v-if="pendingCancel" icon="restart-alt" :label="$t('billing.restore.title')" :description="$t('billing.restore.description')">
              <button type="button" class="rmm-btn h-9!" :disabled="!!busy" data-test="billing-restore" @click="restore">{{ $t('billing.restore.action') }}</button>
            </SettingsRow>
            <SettingsRow v-else icon="cancel" :label="$t('billing.cancel.title')" :description="$t('billing.cancel.description')">
              <button type="button" class="rmm-btn h-9! text-(--err)!" :disabled="!!busy" data-test="billing-cancel" @click="cancelOpen = true">{{ $t('billing.cancel.action') }}</button>
            </SettingsRow>
          </template>
          <SettingsRow v-else first icon="payments" :label="$t('billing.subscription.none')" :description="$t('billing.subscription.noneDescription')" data-test="billing-none">
            <template v-if="subscription" #badge>
              <span class="rmm-pill" :class="statusTone(subscription.status).cls">{{ $t(statusKey(subscription.status)) }}</span>
            </template>
          </SettingsRow>
          <div class="pb-3"><FormError :message="error" /></div>
        </SettingsCard>

        <SettingsCard :title="$t('billing.plans.title')" :description="$t('billing.plans.description')" data-test="billing-plans">
          <template v-if="anyAnnual" #action>
            <label class="flex items-center gap-2 text-ui text-(--text-2) whitespace-nowrap">
              <RmmCheckbox :checked="annual" :label="$t('billing.plans.annual')" @toggle="annual = !annual" />{{ $t('billing.plans.annual') }}
            </label>
          </template>
          <SettingsRow
            v-for="(plan, i) in overview.plans"
            :key="plan.name"
            :first="i === 0"
            icon="workspace-premium"
            :label="plan.label"
            :description="[plan.perSeat ? $t('billing.plans.perSeat') : $t('billing.plans.flat'), plan.trialDays && !subscription ? $t('billing.plans.trial', { n: plan.trialDays }) : null].filter(Boolean).join(' · ')"
            :data-test="`billing-plan-${plan.name}`"
          >
            <span v-if="live && subscription?.plan === plan.name" class="rmm-pill bg-(--ok-soft) text-(--ok)">
              <RmmIcon name="check-circle" :size="14" />{{ $t('billing.plans.current') }}
            </span>
            <button
              v-else
              type="button"
              class="rmm-btn h-9!"
              :class="live ? '' : 'rmm-btn--primary'"
              :disabled="!!busy"
              :data-test="`billing-choose-${plan.name}`"
              @click="choose(plan)"
            >
              <RmmIcon :name="live ? 'swap-horiz' : 'payments'" :size="16" />{{ live ? $t('billing.plans.switch') : $t('billing.plans.subscribe') }}
            </button>
          </SettingsRow>
          <p class="m-0 pt-2 pb-3 text-ui text-(--text-2) flex gap-2"><RmmIcon name="info" :size="16" />{{ $t('billing.plans.allFeatures') }}</p>
        </SettingsCard>
      </template>
    </template>

    <RmmModal
      v-model:open="changeOpen"
      icon="swap-horiz"
      width="500px"
      :title="$t('billing.change.title', { plan: changing?.label ?? '' })"
      :description="$t('billing.change.description')"
      :primary-label="$t('billing.change.confirm')"
      :primary-disabled="!!busy"
      @primary="confirmChange"
    >
      <FormError :message="error" />
    </RmmModal>

    <RmmModal
      v-model:open="cancelOpen"
      icon="cancel"
      danger
      width="500px"
      :title="$t('billing.cancel.title')"
      :description="$t('billing.cancel.confirmDescription')"
      :primary-label="$t('billing.cancel.confirm')"
      :primary-disabled="!!busy"
      @primary="confirmCancel"
    >
      <FormError :message="error" />
    </RmmModal>
  </SettingsShell>
</template>
