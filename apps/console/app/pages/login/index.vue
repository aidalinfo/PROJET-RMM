<script setup lang="ts">
// Connexion. Ouverte par le fournisseur OAuth du serveur MCP (`/login?…&sig=…`, agent IA sans session),
// elle reprend l'autorisation : le client Better Auth joint la demande signée à la connexion, le serveur
// rend l'URL suivante (écran de consentement, ou retour au client) et la page la suit.
import { authClient, isOAuthSignatureError, oauthRedirectUrl, oauthRequestExpired, oauthSearch } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'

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
// affichées ; le premier champ en erreur reçoit le focus.
const emailError = ref<string | null>(null)
const passwordError = ref<string | null>(null)
const emailInput = ref<HTMLInputElement | null>(null)
const passwordInput = ref<HTMLInputElement | null>(null)
/** Forme minimale d'une adresse (celle du navigateur) : quelque chose, « @ », un domaine. Le serveur juge le reste. */
const EMAIL_SHAPE = /^[^\s@]+@[^\s@]+$/

function checkEmail(): string | null {
  const value = email.value.trim()
  if (!value) return t('auth.login.errors.emailRequired')
  return EMAIL_SHAPE.test(value) ? null : t('auth.login.errors.emailInvalid')
}
function checkPassword(): string | null {
  return password.value ? null : t('auth.login.errors.passwordRequired')
}
watch(email, () => { if (emailError.value) emailError.value = checkEmail() })
watch(password, () => { if (passwordError.value) passwordError.value = checkPassword() })

async function submit() {
  error.value = null
  emailError.value = checkEmail()
  passwordError.value = checkPassword()
  if (emailError.value || passwordError.value) {
    ;(emailError.value ? emailInput : passwordInput).value?.focus()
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
  <form class="flex flex-col gap-4" novalidate data-test="login-form" @submit.prevent="submit">
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('auth.fields.email') }}</span>
      <input
        ref="emailInput"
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
      <span v-if="emailError" id="login-email-error" class="rmm-field-error" data-test="login-email-error"><RmmIcon name="error" :size="16" />{{ emailError }}</span>
    </label>
    <label class="flex flex-col gap-1.5">
      <span class="flex justify-between rmm-label">
        <span>{{ $t('auth.fields.password') }}</span>
        <NuxtLink to="/forgot-password">{{ $t('auth.login.forgot') }}</NuxtLink>
      </span>
      <input
        ref="passwordInput"
        v-model="password"
        type="password"
        required
        autocomplete="current-password"
        class="rmm-input rmm-input--lg"
        :aria-invalid="passwordError ? 'true' : undefined"
        :aria-describedby="passwordError ? 'login-password-error' : undefined"
        data-test="login-password"
      >
      <span v-if="passwordError" id="login-password-error" class="rmm-field-error" data-test="login-password-error"><RmmIcon name="error" :size="16" />{{ passwordError }}</span>
    </label>
    <FormError :message="error" />
    <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg mt-1" :disabled="pending">
      {{ pending ? $t('common.loading') : $t('auth.login.submit') }}
    </button>
  </form>
</template>
