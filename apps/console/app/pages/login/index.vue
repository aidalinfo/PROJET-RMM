<script setup lang="ts">
// Connexion. Ouverte par le fournisseur OAuth du serveur MCP (`/login?…&sig=…`, agent IA sans session),
// elle reprend l'autorisation : le client Better Auth joint la demande signée à la connexion, le serveur
// rend l'URL suivante (écran de consentement, ou retour au client) et la page la suit.
import { authClient, isOAuthSignatureError, oauthRedirectUrl, oauthRequestExpired, oauthSearch } from '~/utils/auth-client'
import { authErrorKey, authExceptionKey } from '~/utils/auth-errors'
import { emailProblem, focusFirstInvalid, passwordProblem } from '~/utils/auth-validation'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const route = useRoute()
const email = ref('')
const password = ref('')
const pending = ref(false)
const error = ref<string | null>(null)
// Demande d'autorisation d'un agent IA expirée (ou refusée par le fournisseur) : message dédié et lien
// pour se connecter à la console sans elle.
const oauthExpired = ref(oauthRequestExpired())

useHead({ title: () => t('auth.login.title') })

function redirectTarget(): string {
  const r = route.query.redirect
  return typeof r === 'string' && r.startsWith('/') && !r.startsWith('//') ? r : '/'
}

// Erreurs de champ dans la charte (#125) : le formulaire est en `novalidate`, la bulle de validation du
// navigateur (dans sa langue à lui) n'apparaît plus. Vérifiées à l'envoi, puis à chaque saisie une fois
// affichées ; le premier champ en erreur reçoit le focus (utils/auth-validation.ts).
const form = ref<HTMLFormElement | null>(null)
const emailError = ref<string | null>(null)
const passwordError = ref<string | null>(null)
const msg = (key: string | null) => (key ? t(key) : null)
watch(email, () => { if (emailError.value) emailError.value = msg(emailProblem(email.value)) })
watch(password, () => { if (passwordError.value) passwordError.value = msg(passwordProblem(password.value)) })

async function submit() {
  error.value = null
  emailError.value = msg(emailProblem(email.value))
  passwordError.value = msg(passwordProblem(password.value))
  if (emailError.value || passwordError.value) {
    await focusFirstInvalid(form.value)
    return
  }
  pending.value = true
  try {
    const { data, error: err } = await authClient.signIn.email({ email: email.value.trim(), password: password.value })
    if (err) {
      if (isOAuthSignatureError(err)) {
        oauthExpired.value = true
        return
      }
      error.value = t(authErrorKey(err))
      return
    }
    if (data && 'twoFactorRedirect' in data && data.twoFactorRedirect) {
      // La demande OAuth signée suit telle quelle (sa signature porte sur la chaîne brute).
      const search = oauthSearch()
      await navigateTo(search ? `/login/two-factor${search}` : { path: '/login/two-factor', query: { redirect: redirectTarget() } })
      return
    }
    const next = oauthRedirectUrl(data)
    await navigateTo(next ?? redirectTarget(), next ? { external: true } : undefined)
  } catch (e) {
    error.value = t(authExceptionKey(e))
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <AuthHeading :title="$t('auth.login.title')" :subtitle="$t('auth.login.subtitle')" />
  <div v-if="oauthExpired" role="alert" class="flex flex-col gap-1.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="oauth-expired">
    <span>{{ $t('mcp.login.expired') }}</span>
    <a href="/login" class="self-start" data-test="oauth-expired-login">{{ $t('mcp.login.withoutRequest') }}</a>
  </div>
  <form ref="form" class="flex flex-col gap-4" novalidate data-test="login-form" @submit.prevent="submit">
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
        :aria-describedby="emailError ? 'login-email-error' : undefined"
        data-test="login-email"
      >
      <FieldError id="login-email-error" :message="emailError" />
    </label>
    <label class="flex flex-col gap-1.5">
      <span class="flex justify-between rmm-label">
        <span>{{ $t('auth.fields.password') }}</span>
        <NuxtLink to="/forgot-password">{{ $t('auth.login.forgot') }}</NuxtLink>
      </span>
      <input
        v-model="password"
        type="password"
        required
        autocomplete="current-password"
        class="rmm-input rmm-input--lg"
        :aria-invalid="passwordError ? 'true' : undefined"
        :aria-describedby="passwordError ? 'login-password-error' : undefined"
        data-test="login-password"
      >
      <FieldError id="login-password-error" :message="passwordError" />
    </label>
    <FormError :message="error" />
    <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg mt-1" :disabled="pending">
      {{ pending ? $t('common.loading') : $t('auth.login.submit') }}
    </button>
  </form>
</template>
