<script setup lang="ts">
import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const email = ref('')
const pending = ref(false)
const error = ref<string | null>(null)

useHead({ title: () => t('auth.forgot.title') })

async function submit() {
  error.value = null
  pending.value = true
  try {
    const { error: err } = await authClient.requestPasswordReset({ email: email.value.trim(), redirectTo: '/reset-password' })
    // Même écran que l'adresse existe ou non (le texte de la maquette le dit : « Si un compte existe… »).
    if (err && err.status !== 404) {
      error.value = t(authErrorKey(err))
      return
    }
    await navigateTo('/forgot-password/sent')
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <BackButton to="/login" />
  <AuthHeading :title="$t('auth.forgot.title')" :subtitle="$t('auth.forgot.subtitle')" />
  <form class="flex flex-col gap-7" @submit.prevent="submit">
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('auth.fields.email') }}</span>
      <input v-model="email" type="email" required autocomplete="username" :placeholder="$t('auth.fields.emailPlaceholder')" class="rmm-input rmm-input--lg">
    </label>
    <FormError :message="error" />
    <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg" :disabled="pending">{{ $t('auth.forgot.submit') }}</button>
  </form>
</template>
