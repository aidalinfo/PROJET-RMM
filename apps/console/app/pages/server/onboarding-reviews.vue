<script setup lang="ts">
// Structures hors de France déclarées à l'onboarding (issue #263, ADR 0037) : l'administrateur de l'instance
// les approuve (vérifiées) ou les refuse (motif montré à la structure). La revue ne montre que la fiche
// déclarée et l'adresse du compte déclarant : ni contrat, ni signataire. Le serveur refuse la revue de sa
// propre déclaration et les sessions d'usurpation.
import { displayForeignId, type ForeignIdKind } from '#shared/foreign-company'
import { formatDateTime } from '~/utils/parc-format'

interface Review {
  id: string
  country: string
  userEmail: string | null
  createdAt: string
  company: {
    name: string
    address: string | null
    postalCode: string | null
    city: string | null
    idKind?: ForeignIdKind
    companyId?: string
    autoCheck?: 'disabled' | 'unavailable' | 'not_found' | 'no_name' | 'none' | 'other_id'
  }
}

const { t, locale } = useI18n()
const toast = useToast()
const { isInstanceAdmin } = useConsole()

useBreadcrumbs(['nav.server', 'onboarding.reviews.title'])
useHead({ title: () => t('onboarding.reviews.title') })

const reviews = ref<Review[]>([])
const enabled = ref(true)
const state = ref<'pending' | 'success' | 'error'>('pending')
const notes = reactive<Record<string, string>>({})
const busy = ref<string | null>(null)
const errors = reactive<Record<string, string | null>>({})

async function load() {
  state.value = 'pending'
  try {
    const res = await $fetch<{ enabled: boolean; reviews: Review[] }>('/api/console/onboarding-reviews')
    enabled.value = res.enabled
    reviews.value = res.reviews
    state.value = 'success'
  } catch {
    state.value = 'error'
  }
}
onMounted(() => {
  if (isInstanceAdmin.value) void load()
})
watch(isInstanceAdmin, (admin) => {
  if (admin && state.value !== 'success') void load()
})

function countryName(code: string): string {
  return new Intl.DisplayNames([locale.value], { type: 'region', fallback: 'code' }).of(code) ?? code
}
function place(r: Review): string {
  return [r.company.address, [r.company.postalCode, r.company.city].filter(Boolean).join(' ')].filter(Boolean).join(', ')
}

async function decide(r: Review, decision: 'approve' | 'reject') {
  busy.value = r.id
  errors[r.id] = null
  try {
    await $fetch(`/api/console/onboarding-reviews/${r.id}`, { method: 'POST', body: { decision, note: notes[r.id] ?? '' } })
    toast.add({ title: t(`onboarding.reviews.${decision === 'approve' ? 'approved' : 'rejected'}`, { name: r.company.name }), icon: 'i-material-symbols-check-circle-outline-rounded' })
    reviews.value = reviews.value.filter((x) => x.id !== r.id)
  } catch (e) {
    const code = (e as { data?: { data?: { code?: string } } })?.data?.data?.code
    if (code === 'NOT_FOUND') {
      toast.add({ title: t('onboarding.reviews.errors.NOT_FOUND') })
      await load()
      return
    }
    errors[r.id] = code === 'SELF_REVIEW' || code === 'INVALID_INPUT' ? t(`onboarding.reviews.errors.${code}`) : t('errors.generic')
  } finally {
    busy.value = null
  }
}
</script>

<template>
  <div class="max-w-4xl mx-auto flex flex-col gap-6" data-test="onboarding-reviews">
    <div class="rmm-page-head">
      <div class="flex flex-col gap-1.5">
        <h1 class="rmm-h1">{{ $t('onboarding.reviews.title') }}</h1>
        <p class="m-0 text-(--text-2)">{{ $t('onboarding.reviews.subtitle') }}</p>
      </div>
    </div>

    <div v-if="!isInstanceAdmin" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="forbidden">{{ $t('onboarding.reviews.forbidden') }}</div>
    <ErrorState v-else-if="state === 'error'" card :title="$t('onboarding.reviews.loadError')" @retry="load" />
    <div v-else-if="state === 'pending'" class="rmm-card px-5 py-16 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <div v-else-if="!enabled" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="reviews-disabled">{{ $t('onboarding.reviews.disabled') }}</div>
    <div v-else-if="reviews.length === 0" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="reviews-empty">{{ $t('onboarding.reviews.empty') }}</div>
    <template v-else>
      <p class="m-0 text-ui text-(--text-2)">{{ $t('onboarding.reviews.hint') }}</p>
      <section v-for="r in reviews" :key="r.id" class="rmm-card p-5 flex flex-col gap-3" :data-test="`review-${r.id}`">
        <h2 class="font-semibold">{{ r.company.name }}</h2>
        <dl class="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-2 text-ui">
          <dt class="text-(--text-2)">{{ $t('onboarding.company.country') }}</dt><dd>{{ countryName(r.country) }}</dd>
          <template v-if="r.company.idKind && r.company.companyId">
            <dt class="text-(--text-2)">{{ $t(`onboarding.foreign.idLabel.${r.company.idKind}`) }}</dt><dd class="font-mono">{{ displayForeignId(r.country, r.company.idKind, r.company.companyId) }}</dd>
          </template>
          <dt class="text-(--text-2)">{{ $t('onboarding.company.address') }}</dt><dd>{{ place(r) || '—' }}</dd>
          <template v-if="r.company.autoCheck"><dt class="text-(--text-2)">{{ $t('onboarding.foreign.sourceLabel') }}</dt><dd>{{ $t(`onboarding.reviews.autoCheck.${r.company.autoCheck}`) }}</dd></template>
        </dl>
        <p class="m-0 text-small text-(--text-3)">{{ $t('onboarding.reviews.declaredBy', { email: r.userEmail ?? '—', date: formatDateTime(r.createdAt, locale) }) }}</p>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('onboarding.reviews.note') }}</span>
          <input v-model="notes[r.id]" class="rmm-input" maxlength="500" :data-test="`review-note-${r.id}`">
        </label>
        <FormError :message="errors[r.id] ?? null" />
        <div class="flex justify-end gap-2.5">
          <button type="button" class="rmm-btn" :disabled="busy !== null" :data-test="`review-reject-${r.id}`" @click="decide(r, 'reject')">{{ $t('onboarding.reviews.reject') }}</button>
          <button type="button" class="rmm-btn rmm-btn--primary" :disabled="busy !== null" :data-test="`review-approve-${r.id}`" @click="decide(r, 'approve')">{{ $t('onboarding.reviews.approve') }}</button>
        </div>
      </section>
    </template>
  </div>
</template>
