<script setup lang="ts">
// Choix d'un nouveau mot de passe depuis le lien reçu (absent de la maquette : écart E5).
import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const route = useRoute()
const token = computed(() => (typeof route.query.token === 'string' ? route.query.token : ''))
const invalidLink = computed(() => !token.value || route.query.error === 'INVALID_TOKEN')
const password = ref('')
const confirm = ref('')
const pending = ref(false)
const done = ref(false)
const error = ref<string | null>(null)

useHead({ title: () => t('auth.reset.title') })

async function submit() {
  error.value = null
  if (password.value.length < 12) {
    error.value = t('auth.reset.tooShort')
    return
  }
  if (password.value !== confirm.value) {
    error.value = t('auth.reset.mismatch')
    return
  }
  pending.value = true
  try {
    const { error: err } = await authClient.resetPassword({ newPassword: password.value, token: token.value })
    if (err) {
      error.value = t(authErrorKey(err))
      return
    }
    done.value = true
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <template v-if="done">
    <span class="size-[52px] rounded-(--radius) bg-(--ok-soft) text-(--ok) grid place-items-center"><RmmIcon name="check-circle" :size="28" /></span>
    <AuthHeading :title="$t('auth.reset.doneTitle')" :subtitle="$t('auth.reset.doneSubtitle')" />
    <NuxtLink to="/login" class="rmm-btn rmm-btn--primary rmm-btn--lg no-underline hover:no-underline">{{ $t('auth.sent.back') }}</NuxtLink>
  </template>
  <template v-else-if="invalidLink">
    <span class="size-[52px] rounded-(--radius) bg-(--err-soft) text-(--err) grid place-items-center"><RmmIcon name="error" :size="28" /></span>
    <AuthHeading :title="$t('auth.reset.invalidTitle')" :subtitle="$t('auth.reset.invalidSubtitle')" />
    <NuxtLink to="/forgot-password" class="rmm-btn rmm-btn--lg no-underline hover:no-underline">{{ $t('auth.reset.again') }}</NuxtLink>
  </template>
  <template v-else>
    <BackButton to="/login" />
    <AuthHeading :title="$t('auth.reset.title')" :subtitle="$t('auth.reset.subtitle')" />
    <form class="flex flex-col gap-4" @submit.prevent="submit">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.fields.newPassword') }}</span>
        <input v-model="password" type="password" required autocomplete="new-password" class="rmm-input rmm-input--lg">
        <span class="text-small text-(--text-3)">{{ $t('auth.fields.passwordHint') }}</span>
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.fields.confirmPassword') }}</span>
        <input v-model="confirm" type="password" required autocomplete="new-password" class="rmm-input rmm-input--lg">
      </label>
      <FormError :message="error" />
      <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg mt-1" :disabled="pending">{{ $t('auth.reset.submit') }}</button>
    </form>
  </template>
</template>
