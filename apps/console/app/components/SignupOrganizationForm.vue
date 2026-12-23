<script setup lang="ts">
// Création de son organisation par une personne connectée, née de l'inscription libre (ADR 0035, lot L3) : nom,
// pays et accords, jamais pré-cochés. Le serveur contrôle tout de nouveau (server/lib/signup/service.ts).
import { COUNTRY_CODES, FRENCH_DROM } from '#shared/foreign-company'
import { ORGANIZATION_NAME_MAX, type LegalDocument, type SignupInfo } from '#shared/signup'

import { authErrorKey } from '~/utils/auth-errors'
import { focusFirstInvalid } from '~/utils/auth-validation'
import { signupApiError } from '~/utils/signup-api'

const props = defineProps<{ info: SignupInfo }>()
const emit = defineEmits<{ created: [organizationId: string] }>()

const { t, locale } = useI18n()

const organizationName = ref('')
const country = ref('')
const terms = ref(false)
const privacy = ref(false)
const newsletter = ref(false)

const countries = computed(() => {
  const names = new Intl.DisplayNames([locale.value], { type: 'region', fallback: 'code' })
  return COUNTRY_CODES.filter((c) => !(FRENCH_DROM as readonly string[]).includes(c))
    .map((code) => ({ code, label: names.of(code) ?? code }))
    .sort((a, b) => a.label.localeCompare(b.label, locale.value))
})

type FieldKey = 'organizationName' | 'country' | 'terms' | 'privacy'
const checks: Record<FieldKey, () => string | null> = {
  organizationName: () => (organizationName.value.trim() ? null : 'signup.validation.organization'),
  country: () => (country.value ? null : 'signup.validation.country'),
  terms: () => (terms.value ? null : 'signup.validation.terms'),
  privacy: () => (privacy.value ? null : 'signup.validation.privacy'),
}
const FIELDS = Object.keys(checks) as FieldKey[]
/** Clé i18n du message de chaque champ ; affiché à l'envoi, puis revu à chaque saisie. */
const problems = ref<Partial<Record<FieldKey, string | null>>>({})
const message = (key: FieldKey) => (problems.value[key] ? t(problems.value[key] as string) : null)
watch([organizationName, country, terms, privacy], () => {
  for (const key of FIELDS) if (problems.value[key]) problems.value[key] = checks[key]()
})

const form = ref<HTMLFormElement | null>(null)
const pending = ref(false)
const error = ref<string | null>(null)

async function submit() {
  if (pending.value) return
  error.value = null
  problems.value = Object.fromEntries(FIELDS.map((key) => [key, checks[key]()]))
  if (FIELDS.some((key) => problems.value[key])) {
    await focusFirstInvalid(form.value)
    return
  }
  pending.value = true
  try {
    const { organizationId } = await $fetch<{ organizationId: string }>('/api/console/signup', {
      method: 'POST',
      body: { organizationName: organizationName.value.trim(), country: country.value, consents: { terms: terms.value, privacy: privacy.value, newsletter: newsletter.value } },
    })
    emit('created', organizationId)
  } catch (e) {
    const { code, field, status } = signupApiError(e)
    if (code === 'SIGN_UP_INVALID' && field && field in checks) {
      problems.value[field as FieldKey] = 'signup.validation.refused'
      await focusFirstInvalid(form.value)
    } else {
      error.value = t(authErrorKey({ code, status }))
    }
  } finally {
    pending.value = false
  }
}

const href = (document: LegalDocument) => props.info.documents[document]
</script>

<template>
  <form ref="form" class="flex flex-col gap-4" novalidate data-test="signup-organization-form" @submit.prevent="submit">
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('signup.fields.organization') }}</span>
      <input
        v-model="organizationName"
        required
        autocomplete="organization"
        :maxlength="ORGANIZATION_NAME_MAX"
        class="rmm-input rmm-input--lg"
        :aria-invalid="problems.organizationName ? 'true' : undefined"
        :aria-describedby="problems.organizationName ? 'signup-organization-error' : undefined"
        data-test="signup-organization"
      >
      <FieldError id="signup-organization-error" :message="message('organizationName')" />
    </label>
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('signup.fields.country') }}</span>
      <select
        v-model="country"
        required
        autocomplete="country"
        class="rmm-input rmm-input--lg cursor-pointer"
        :aria-invalid="problems.country ? 'true' : undefined"
        :aria-describedby="problems.country ? 'signup-country-error' : undefined"
        data-test="signup-country"
      >
        <option value="" disabled>{{ $t('signup.fields.chooseCountry') }}</option>
        <option v-for="c in countries" :key="c.code" :value="c.code">{{ c.label }}</option>
      </select>
      <FieldError id="signup-country-error" :message="message('country')" />
    </label>

    <fieldset class="m-0 p-0 border-0 flex flex-col gap-3">
      <legend class="rmm-label p-0 mb-2">{{ $t('signup.consents.legend') }}</legend>
      <div class="flex flex-col gap-1">
        <div class="flex items-start gap-2.5">
          <input
            id="signup-terms"
            v-model="terms"
            type="checkbox"
            required
            class="mt-0.5 size-[18px] flex-none cursor-pointer accent-(--accent)"
            :aria-invalid="problems.terms ? 'true' : undefined"
            :aria-describedby="problems.terms ? 'signup-terms-error' : undefined"
            data-test="signup-terms"
          >
          <i18n-t keypath="signup.consents.terms" tag="label" for="signup-terms" class="text-ui cursor-pointer" scope="global">
            <template #cgu><a :href="href('cgu')" target="_blank" rel="noopener">{{ $t('signup.documents.cgu') }}</a></template>
            <template #cgv><a :href="href('cgv')" target="_blank" rel="noopener">{{ $t('signup.documents.cgv') }}</a></template>
          </i18n-t>
        </div>
        <FieldError id="signup-terms-error" :message="message('terms')" />
      </div>
      <div class="flex flex-col gap-1">
        <div class="flex items-start gap-2.5">
          <input
            id="signup-privacy"
            v-model="privacy"
            type="checkbox"
            required
            class="mt-0.5 size-[18px] flex-none cursor-pointer accent-(--accent)"
            :aria-invalid="problems.privacy ? 'true' : undefined"
            :aria-describedby="problems.privacy ? 'signup-privacy-error' : undefined"
            data-test="signup-privacy"
          >
          <i18n-t keypath="signup.consents.privacy" tag="label" for="signup-privacy" class="text-ui cursor-pointer" scope="global">
            <template #privacy><a :href="href('privacy')" target="_blank" rel="noopener">{{ $t('signup.documents.privacy') }}</a></template>
            <template #dpa><a :href="href('dpa')" target="_blank" rel="noopener">{{ $t('signup.documents.dpa') }}</a></template>
          </i18n-t>
        </div>
        <FieldError id="signup-privacy-error" :message="message('privacy')" />
      </div>
      <div v-if="info.newsletter" class="flex items-start gap-2.5">
        <input id="signup-newsletter" v-model="newsletter" type="checkbox" class="mt-0.5 size-[18px] flex-none cursor-pointer accent-(--accent)" data-test="signup-newsletter">
        <label for="signup-newsletter" class="text-ui cursor-pointer">{{ $t('signup.consents.newsletter') }}</label>
      </div>
    </fieldset>

    <FormError :message="error" />
    <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg mt-1" :disabled="pending" data-test="signup-organization-submit">
      {{ pending ? $t('common.loading') : $t('signup.organization.submit') }}
    </button>
  </form>
</template>
