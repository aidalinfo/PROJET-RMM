<script setup lang="ts">
import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const route = useRoute()
const email = ref('')
const password = ref('')
const pending = ref(false)
const error = ref<string | null>(null)

useHead({ title: () => t('auth.login.title') })

function redirectTarget(): string {
  const r = route.query.redirect
  return typeof r === 'string' && r.startsWith('/') && !r.startsWith('//') ? r : '/'
}

async function submit() {
  error.value = null
  pending.value = true
  try {
    const { data, error: err } = await authClient.signIn.email({ email: email.value.trim(), password: password.value })
    if (err) {
      error.value = t(authErrorKey(err))
      return
    }
    if (data && 'twoFactorRedirect' in data && data.twoFactorRedirect) {
      await navigateTo({ path: '/login/two-factor', query: { redirect: redirectTarget() } })
      return
    }
    await navigateTo(redirectTarget())
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <AuthHeading :title="$t('auth.login.title')" :subtitle="$t('auth.login.subtitle')" />
  <form class="flex flex-col gap-4" @submit.prevent="submit">
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('auth.fields.email') }}</span>
      <input v-model="email" type="email" required autocomplete="username" :placeholder="$t('auth.fields.emailPlaceholder')" class="rmm-input rmm-input--lg">
    </label>
    <label class="flex flex-col gap-1.5">
      <span class="flex justify-between rmm-label">
        <span>{{ $t('auth.fields.password') }}</span>
        <NuxtLink to="/forgot-password">{{ $t('auth.login.forgot') }}</NuxtLink>
      </span>
      <input v-model="password" type="password" required autocomplete="current-password" :placeholder="$t('auth.fields.passwordPlaceholder')" class="rmm-input rmm-input--lg">
    </label>
    <FormError :message="error" />
    <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg mt-1" :disabled="pending">
      {{ pending ? $t('common.loading') : $t('auth.login.submit') }}
    </button>
  </form>
</template>
