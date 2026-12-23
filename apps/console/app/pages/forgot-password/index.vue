<script setup lang="ts">
import { authClient } from '~/utils/auth-client'
import { authErrorKey, authExceptionKey } from '~/utils/auth-errors'
import { emailProblem, focusFirstInvalid } from '~/utils/auth-validation'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const email = ref('')
const pending = ref(false)
const error = ref<string | null>(null)

useHead({ title: () => t('auth.forgot.title') })

// Erreur de champ dans la charte, sans bulle du navigateur (#125).
const form = ref<HTMLFormElement | null>(null)
const emailError = ref<string | null>(null)
function checkEmail() {
  const problem = emailProblem(email.value)
  emailError.value = problem ? t(problem) : null
}
watch(email, () => { if (emailError.value) checkEmail() })

async function submit() {
  error.value = null
  checkEmail()
  if (emailError.value) {
    await focusFirstInvalid(form.value)
    return
  }
  pending.value = true
  try {
    const { error: err } = await authClient.requestPasswordReset({ email: email.value.trim(), redirectTo: '/reset-password' })
    // Même écran que l'adresse existe ou non (le texte de la maquette le dit : « Si un compte existe… »).
    if (err && err.status !== 404) {
      error.value = t(authErrorKey(err))
      return
    }
    await navigateTo('/forgot-password/sent')
  } catch (e) {
    error.value = t(authExceptionKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <BackButton to="/login" />
  <AuthHeading :title="$t('auth.forgot.title')" :subtitle="$t('auth.forgot.subtitle')" />
  <form ref="form" class="flex flex-col gap-7" novalidate data-test="forgot-form" @submit.prevent="submit">
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('auth.fields.email') }}</span>
      <input
        v-model="email"
        type="email"
        required
        autocomplete="username"
        :placeholder="$t('auth.fields.emailPlaceholder')"
        class="rmm-input rmm-input--lg"
        :aria-invalid="emailError ? 'true' : undefined"
        :aria-describedby="emailError ? 'forgot-email-error' : undefined"
        data-test="forgot-email"
      >
      <FieldError id="forgot-email-error" :message="emailError" />
    </label>
    <FormError :message="error" />
    <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg" :disabled="pending">{{ $t('auth.forgot.submit') }}</button>
  </form>
</template>
