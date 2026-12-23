<script setup lang="ts">
// Second facteur. Pendant une autorisation OAuth du serveur MCP, la demande signée est dans l'adresse
// (`?…&sig=…`) : le client Better Auth la joint à la vérification, et la page suit l'URL rendue.
import { authClient, isOAuthSignatureError, oauthRedirectUrl, oauthRequestExpired } from '~/utils/auth-client'
import { authErrorKey, authExceptionKey } from '~/utils/auth-errors'
import { codeProblem, focusFirstInvalid } from '~/utils/auth-validation'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const route = useRoute()
const code = ref('')
const trustDevice = ref(false)
const useBackup = ref(false)
const pending = ref(false)
const error = ref<string | null>(null)
// Demande d'autorisation d'un agent IA expirée (ou refusée par le fournisseur) : message dédié et lien
// pour se connecter à la console sans elle.
const oauthExpired = ref(oauthRequestExpired())

useHead({ title: () => t('auth.twoFactor.title') })

// Erreur sous le champ du code, dans la charte, sans bulle du navigateur (#125).
const form = ref<HTMLFormElement | null>(null)
const codeError = ref<string | null>(null)
function checkCode() {
  const problem = codeProblem(code.value, useBackup.value)
  codeError.value = problem ? t(problem) : null
}
watch(code, () => { if (codeError.value) checkCode() })

async function submit() {
  error.value = null
  checkCode()
  if (codeError.value) {
    await focusFirstInvalid(form.value)
    return
  }
  pending.value = true
  try {
    const value = code.value.trim()
    const { data, error: err } = useBackup.value
      ? await authClient.twoFactor.verifyBackupCode({ code: value, trustDevice: trustDevice.value })
      : await authClient.twoFactor.verifyTotp({ code: value.replace(/\D/g, ''), trustDevice: trustDevice.value })
    if (err) {
      if (isOAuthSignatureError(err)) {
        oauthExpired.value = true
        return
      }
      error.value = t(authErrorKey(err))
      return
    }
    const next = oauthRedirectUrl(data)
    if (next) {
      await navigateTo(next, { external: true })
      return
    }
    const r = route.query.redirect
    await navigateTo(typeof r === 'string' && r.startsWith('/') && !r.startsWith('//') ? r : '/')
  } catch (e) {
    error.value = t(authExceptionKey(e))
  } finally {
    pending.value = false
  }
}

function toggleBackup() {
  useBackup.value = !useBackup.value
  code.value = ''
  error.value = null
  codeError.value = null
}
</script>

<template>
  <BackButton to="/login" />
  <AuthHeading :title="$t('auth.twoFactor.title')" :subtitle="useBackup ? $t('auth.twoFactor.backupSubtitle') : $t('auth.twoFactor.subtitle')" />
  <div v-if="oauthExpired" role="alert" class="flex flex-col gap-1.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="oauth-expired">
    <span>{{ $t('mcp.login.expired') }}</span>
    <a href="/login" class="self-start" data-test="oauth-expired-login">{{ $t('mcp.login.withoutRequest') }}</a>
  </div>
  <form ref="form" class="flex flex-col gap-7" novalidate data-test="two-factor-form" @submit.prevent="submit">
    <div class="flex flex-col gap-1.5">
      <input
        v-if="!useBackup"
        v-model="code"
        inputmode="numeric"
        autocomplete="one-time-code"
        maxlength="6"
        required
        :placeholder="$t('auth.twoFactor.codePlaceholder')"
        :aria-label="$t('auth.twoFactor.codeLabel')"
        class="rmm-input h-[60px]! text-center font-mono text-(length:--h1) tracking-[0.5em]"
        :aria-invalid="codeError ? 'true' : undefined"
        :aria-describedby="codeError ? 'two-factor-code-error' : undefined"
        data-test="two-factor-code"
      >
      <input
        v-else
        v-model="code"
        autocomplete="one-time-code"
        required
        :placeholder="$t('auth.twoFactor.backupPlaceholder')"
        :aria-label="$t('auth.twoFactor.backupLabel')"
        class="rmm-input rmm-input--lg font-mono text-center"
        :aria-invalid="codeError ? 'true' : undefined"
        :aria-describedby="codeError ? 'two-factor-code-error' : undefined"
        data-test="two-factor-code"
      >
      <FieldError id="two-factor-code-error" :message="codeError" />
    </div>
    <label class="flex items-center gap-2.5 text-(--text-2) text-ui cursor-pointer">
      <input v-model="trustDevice" type="checkbox" class="size-4 m-0 accent-(--accent)">{{ $t('auth.twoFactor.trust') }}
    </label>
    <FormError :message="error" />
    <div class="flex flex-col gap-3.5">
      <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg" :disabled="pending">{{ $t('auth.twoFactor.submit') }}</button>
      <a href="#" class="self-center text-ui" @click.prevent="toggleBackup">{{ useBackup ? $t('auth.twoFactor.useApp') : $t('auth.twoFactor.useBackup') }}</a>
    </div>
  </form>
</template>
