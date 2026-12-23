<script setup lang="ts">
// Inscription libre (ADR 0035, lot L3). Fermée par défaut : la route `/api/public/signup` répond alors 404, et
// cette adresse mène à la connexion comme toute page inconnue. Deux écrans :
// - sans jeton : une adresse, à laquelle un lien est envoyé ;
// - avec le jeton du lien (`#jeton=…`) : la personne choisit son nom et son mot de passe, le compte est créé et
//   la session s'ouvre. L'écran de démarrage lui demande ensuite son organisation et ses accords.
import { PERSON_NAME_MAX, SIGNUP_RESEND_SECONDS, signupLinkToken, type SignupInfo } from '#shared/signup'

import { solveAltcha, type AltchaChallenge } from '~/utils/altcha-solver'
import { authClient } from '~/utils/auth-client'
import { authErrorKey } from '~/utils/auth-errors'
import { emailProblem, focusFirstInvalid, newPasswordProblem, personNameProblem } from '~/utils/auth-validation'
import { signupApiError } from '~/utils/signup-api'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const route = useRoute()

/** Jeton du lien ; suivi, car un lien ouvert dans l'onglet de cette page n'en change que le fragment. */
const token = ref(signupLinkToken(route.hash))
watch(() => route.hash, (hash) => {
  token.value = signupLinkToken(hash) ?? token.value
})
useHead({ title: () => t(token.value ? 'signup.complete.title' : 'signup.title') })

const { data: session } = await authClient.getSession()
if (session && !token.value) await navigateTo('/demarrage', { replace: true })

const info = ref<SignupInfo | null>(null)
if (!session || token.value) {
  try {
    info.value = await $fetch<SignupInfo>('/api/public/signup')
  } catch {
    // Fermée (404) ou illisible : rien à proposer ici.
    await navigateTo('/login', { replace: true })
  }
}

const email = ref('')
const name = ref('')
const password = ref('')

type FieldKey = 'email' | 'name' | 'password'
const checks: Record<FieldKey, () => string | null> = {
  email: () => emailProblem(email.value),
  name: () => personNameProblem(name.value),
  password: () => newPasswordProblem(password.value),
}
/** Clé i18n du message de chaque champ ; affiché à l'envoi, puis revu à chaque saisie. */
const problems = ref<Partial<Record<FieldKey, string | null>>>({})
const message = (key: FieldKey) => (problems.value[key] ? t(problems.value[key] as string) : null)
watch([email, name, password], () => {
  for (const key of Object.keys(checks) as FieldKey[]) if (problems.value[key]) problems.value[key] = checks[key]()
})

const form = ref<HTMLFormElement | null>(null)
const step = ref<'idle' | 'checking' | 'sending'>('idle')
const error = ref<string | null>(null)
const abort = new AbortController()
onBeforeUnmount(() => abort.abort())

async function valid(keys: FieldKey[]): Promise<boolean> {
  problems.value = Object.fromEntries(keys.map((key) => [key, checks[key]()]))
  if (!keys.some((key) => problems.value[key])) return true
  await focusFirstInvalid(form.value)
  return false
}

/** Refus du serveur : sous le champ qu'il nomme, sinon en tête du bouton. */
async function show(e: unknown) {
  if (abort.signal.aborted) return
  const { code, field, status } = signupApiError(e)
  if (code === 'SIGN_UP_INVALID' && field && field in checks) {
    problems.value[field as FieldKey] = 'signup.validation.refused'
    await focusFirstInvalid(form.value)
  } else {
    error.value = t(authErrorKey({ code, status }))
  }
}

const sentTo = ref<string | null>(null)
// Le serveur n'envoie pas deux liens à moins d'une minute : le bouton attend, plutôt que d'annoncer un envoi.
const held = ref(false)
let holdTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(holdTimer))

async function request() {
  if (step.value !== 'idle' || held.value) return
  error.value = null
  if (!(await valid(['email']))) return
  step.value = 'checking'
  try {
    const altcha = await solveAltcha(await $fetch<AltchaChallenge>('/api/public/signup/challenge'), abort.signal)
    step.value = 'sending'
    const address = email.value.trim()
    await $fetch('/api/public/signup', { method: 'POST', body: { email: address, altcha } })
    sentTo.value = address
    held.value = true
    clearTimeout(holdTimer)
    holdTimer = setTimeout(() => (held.value = false), SIGNUP_RESEND_SECONDS * 1000)
  } catch (e) {
    await show(e)
  } finally {
    step.value = 'idle'
  }
}

/** Le lien ne peut plus servir : on propose d'en demander un autre, ou de se connecter. */
const spent = ref(false)

async function complete() {
  if (step.value !== 'idle') return
  error.value = null
  if (!(await valid(['name', 'password']))) return
  step.value = 'sending'
  try {
    const created = await $fetch<{ email: string }>('/api/public/signup/complete', { method: 'POST', body: { token: token.value, name: name.value.trim(), password: password.value } })
    const { error: refused } = await authClient.signIn.email({ email: created.email, password: password.value })
    // Compte créé, session refusée (limite de débit) : la page de connexion prend la suite.
    await navigateTo(refused ? { path: '/login', query: { redirect: '/demarrage' } } : '/demarrage', { replace: true })
  } catch (e) {
    spent.value = ['SIGN_UP_LINK_INVALID', 'SIGN_UP_ACCOUNT_EXISTS'].includes(signupApiError(e).code ?? '')
    await show(e)
  } finally {
    step.value = 'idle'
  }
}

async function again() {
  await navigateTo('/inscription', { replace: true })
  token.value = null
  spent.value = false
  error.value = null
}
</script>

<template>
  <div v-if="!info" />
  <template v-else-if="token">
    <AuthHeading :title="$t('signup.complete.title')" :subtitle="$t('signup.complete.subtitle')" />
    <form ref="form" class="flex flex-col gap-4" novalidate data-test="signup-complete" @submit.prevent="complete">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.fields.name') }}</span>
        <input
          v-model="name"
          required
          autocomplete="name"
          :maxlength="PERSON_NAME_MAX"
          :placeholder="$t('auth.fields.namePlaceholder')"
          class="rmm-input rmm-input--lg"
          :aria-invalid="problems.name ? 'true' : undefined"
          :aria-describedby="problems.name ? 'signup-name-error' : undefined"
          data-test="signup-name"
        >
        <FieldError id="signup-name-error" :message="message('name')" />
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.fields.password') }}</span>
        <input
          v-model="password"
          type="password"
          required
          autocomplete="new-password"
          class="rmm-input rmm-input--lg"
          :aria-invalid="problems.password ? 'true' : undefined"
          :aria-describedby="problems.password ? 'signup-password-error' : 'signup-password-hint'"
          data-test="signup-password"
        >
        <FieldError id="signup-password-error" :message="message('password')" />
        <span v-if="!problems.password" id="signup-password-hint" class="text-small text-(--text-3)">{{ $t('auth.fields.passwordHint') }}</span>
      </label>
      <FormError :message="error" />
      <button v-if="spent" type="button" class="rmm-btn rmm-btn--lg mt-1" data-test="signup-again" @click="again">{{ $t('signup.complete.again') }}</button>
      <button v-else type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg mt-1" :disabled="step !== 'idle'" data-test="signup-complete-submit">
        {{ step === 'idle' ? $t('signup.complete.submit') : $t('common.loading') }}
      </button>
    </form>
    <p class="m-0 text-ui text-(--text-2)">{{ $t('signup.haveAccount') }} <NuxtLink to="/login">{{ $t('signup.signIn') }}</NuxtLink></p>
  </template>
  <template v-else-if="sentTo">
    <span class="size-[52px] rounded-(--radius) bg-(--ok-soft) text-(--ok) grid place-items-center"><RmmIcon name="check-circle" :size="28" /></span>
    <AuthHeading :title="$t('signup.sent.title')" :subtitle="$t('signup.sent.subtitle', { email: sentTo })" />
    <p class="m-0 text-(--text-2)">{{ $t('signup.sent.existing') }}</p>
    <FormError :message="error" />
    <button type="button" class="rmm-btn rmm-btn--lg" :disabled="held || step !== 'idle'" data-test="signup-resend" @click="request">
      {{ step === 'checking' ? $t('signup.checking') : $t('signup.sent.resend') }}
    </button>
    <p v-if="held" class="m-0 text-small text-(--text-3)">{{ $t('signup.sent.hold') }}</p>
    <NuxtLink to="/login">{{ $t('auth.sent.back') }}</NuxtLink>
  </template>
  <template v-else>
    <AuthHeading :title="$t('signup.title')" :subtitle="$t('signup.subtitle')" />
    <form ref="form" class="flex flex-col gap-4" novalidate data-test="signup-form" @submit.prevent="request">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('signup.fields.email') }}</span>
        <input
          v-model="email"
          type="email"
          required
          autocomplete="username"
          :placeholder="$t('auth.fields.emailPlaceholder')"
          class="rmm-input rmm-input--lg"
          :aria-invalid="problems.email ? 'true' : undefined"
          :aria-describedby="problems.email ? 'signup-email-error' : undefined"
          data-test="signup-email"
        >
        <FieldError id="signup-email-error" :message="message('email')" />
      </label>
      <i18n-t keypath="signup.privacy" tag="p" class="m-0 text-small text-(--text-3)" scope="global">
        <template #privacy><a :href="info.documents.privacy" target="_blank" rel="noopener">{{ $t('signup.documents.privacy') }}</a></template>
      </i18n-t>
      <FormError :message="error" />
      <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg mt-1" :disabled="step !== 'idle'" data-test="signup-submit">
        {{ step === 'idle' ? $t('signup.submit') : step === 'checking' ? $t('signup.checking') : $t('common.loading') }}
      </button>
    </form>
    <p class="m-0 text-ui text-(--text-2)">{{ $t('signup.haveAccount') }} <NuxtLink to="/login">{{ $t('signup.signIn') }}</NuxtLink></p>
  </template>
</template>
