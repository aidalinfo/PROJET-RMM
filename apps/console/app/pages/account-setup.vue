<script setup lang="ts">
// « Sécuriser mon compte » (issue #315) : un administrateur de l'organisation exige un nouveau mot de passe
// ou la double authentification. Le middleware de navigation y mène tant qu'une exigence est en attente ;
// le serveur refuse tout le reste (garde de Better Auth, garde des routes de la console, jeton de la
// couture sans organisation). Les exigences se lèvent côté serveur : changement de mot de passe réussi,
// 2FA activée.
import { renderSVG } from 'uqr'

import { pendingAccountRequirements, type RequirementFields } from '#shared/account-requirements'

import { authClient } from '~/utils/auth-client'
import { authErrorKey, authExceptionKey } from '~/utils/auth-errors'

definePageMeta({ layout: 'auth' })

const { t } = useI18n()
const toast = useToast()
const session = authClient.useSession()

useHead({ title: () => t('accountSetup.title') })

// Compte relu au serveur après chaque étape : `refetch()` de `useSession` est annulé par le rafraîchissement que
// Better Auth lance lui-même après l'appel, et se résout avant la mise à jour. Une session plus récente prend le relais.
const account = ref<RequirementFields | undefined>(session.value.data?.user as RequirementFields | undefined)
watch(() => session.value.data?.user, (user) => { if (user) account.value = user as RequirementFields })
const pending = computed(() => pendingAccountRequirements(account.value))
const needsPassword = computed(() => pending.value.includes('password'))
const needsTwoFactor = computed(() => pending.value.includes('two-factor'))

// Relecture du compte ou déconnexion sans réponse du serveur : dit au-dessus de « Me déconnecter ». Une relecture
// manquée se rejoue, l'étape qui la précède étant déjà acquise côté serveur.
const sessionError = ref<string | null>(null)
const refreshFailed = ref(false)

async function refreshSession() {
  sessionError.value = null
  refreshFailed.value = false
  try {
    const { data } = await authClient.getSession()
    if (!data) {
      await navigateTo('/login')
      return
    }
    account.value = data.user as RequirementFields
    if (pending.value.length === 0) await navigateTo('/')
  } catch (e) {
    sessionError.value = t(authExceptionKey(e))
    refreshFailed.value = true
  }
}

// Mot de passe : actuel, nouveau, confirmation (mêmes règles que Paramètres › Sécurité).
const pwd = reactive({ current: '', next: '', confirm: '' })
const pwdError = ref<string | null>(null)
const pwdPending = ref(false)
const strength = computed(() => {
  const v = pwd.next
  return [v.length >= 12, /[A-Z]/.test(v) && /[a-z]/.test(v), /\d/.test(v), /[^A-Za-z0-9]/.test(v)].filter(Boolean).length
})
// Le serveur le refuse aussi (PASSWORD_UNCHANGED).
const unchanged = computed(() => !!pwd.next && pwd.next === pwd.current)
const pwdValid = computed(() => !!pwd.current && !unchanged.value && pwd.next.length >= 12 && strength.value >= 3 && pwd.next === pwd.confirm)

async function changePassword() {
  if (!pwdValid.value || pwdPending.value) return
  pwdPending.value = true
  pwdError.value = null
  try {
    // Les autres sessions tombent : celle d'un tiers qui connaîtrait l'ancien mot de passe aussi.
    const { error } = await authClient.changePassword({ currentPassword: pwd.current, newPassword: pwd.next, revokeOtherSessions: true })
    if (error) {
      pwdError.value = t(authErrorKey(error))
      return
    }
    Object.assign(pwd, { current: '', next: '', confirm: '' })
    toast.add({ title: t('accountSetup.password.done'), icon: 'i-material-symbols-check-circle-outline-rounded' })
    await refreshSession()
  } catch (e) {
    pwdError.value = t(authExceptionKey(e))
  } finally {
    pwdPending.value = false
  }
}

// Double authentification : mot de passe → QR et clé → code à 6 chiffres → codes de secours.
const tfStep = ref<'password' | 'scan' | 'codes'>('password')
const tfPassword = ref('')
const tfCode = ref('')
const tfUri = ref('')
const tfCodes = ref<string[]>([])
const tfError = ref<string | null>(null)
const tfPending = ref(false)
const qrSvg = computed(() => (tfUri.value ? renderSVG(tfUri.value, { border: 1 }) : ''))
const manualKey = computed(() => {
  try {
    return (new URL(tfUri.value).searchParams.get('secret') ?? '').replace(/(.{4})/g, '$1 ').trim()
  } catch {
    return ''
  }
})

async function startTwoFactor() {
  if (!tfPassword.value || tfPending.value) return
  tfPending.value = true
  tfError.value = null
  try {
    const { data, error } = await authClient.twoFactor.enable({ password: tfPassword.value })
    if (error || !data || !('totpURI' in data)) {
      tfError.value = t(authErrorKey(error))
      return
    }
    tfUri.value = data.totpURI
    tfCodes.value = data.backupCodes
    tfPassword.value = ''
    tfStep.value = 'scan'
  } catch (e) {
    tfError.value = t(authExceptionKey(e))
  } finally {
    tfPending.value = false
  }
}

async function verifyTwoFactor() {
  const code = tfCode.value.replace(/\D/g, '')
  if (code.length !== 6 || tfPending.value) return
  tfPending.value = true
  tfError.value = null
  try {
    const { error } = await authClient.twoFactor.verifyTotp({ code })
    if (error) {
      tfError.value = t(authErrorKey(error))
      return
    }
    tfStep.value = 'codes'
    toast.add({ title: t('accountSetup.twoFactor.done'), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch (e) {
    tfError.value = t(authExceptionKey(e))
  } finally {
    tfPending.value = false
  }
}

function downloadCodes() {
  const blob = new Blob([`${tfCodes.value.join('\n')}\n`], { type: 'text/plain;charset=utf-8' })
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = 'codes-de-secours.txt'
  a.click()
  URL.revokeObjectURL(a.href)
}

async function signOut() {
  sessionError.value = null
  refreshFailed.value = false
  try {
    await authClient.signOut()
    resetRmmApiToken()
    await navigateTo('/login')
  } catch (e) {
    sessionError.value = t(authExceptionKey(e))
  }
}
</script>

<template>
  <AuthHeading :title="$t('accountSetup.title')" :subtitle="$t('accountSetup.description')" />

  <section v-if="needsPassword" class="flex flex-col gap-4" data-test="setup-password">
    <div class="flex flex-col gap-1">
      <h2 class="rmm-h2 text-section!">{{ $t('accountSetup.password.title') }}</h2>
      <p class="m-0 text-ui text-(--text-2)">{{ $t('accountSetup.password.description') }}</p>
    </div>
    <form class="flex flex-col gap-4" novalidate @submit.prevent="changePassword">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('settings.security.password.current') }}</span>
        <input v-model="pwd.current" type="password" autocomplete="current-password" class="rmm-input rmm-input--lg" data-test="setup-current-password">
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.fields.newPassword') }}</span>
        <input v-model="pwd.next" type="password" autocomplete="new-password" class="rmm-input rmm-input--lg" data-test="setup-new-password">
        <span class="text-small" :class="!pwd.next ? 'text-(--text-3)' : strength >= 3 ? 'text-(--ok)' : 'text-(--warn)'">
          {{ !pwd.next ? $t('auth.fields.passwordHint') : $t('settings.security.password.strength', { level: $t(`settings.security.password.levels.${strength}`) }) }}
        </span>
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.fields.confirmPassword') }}</span>
        <input v-model="pwd.confirm" type="password" autocomplete="new-password" class="rmm-input rmm-input--lg" data-test="setup-confirm-password">
      </label>
      <FormError :message="unchanged ? $t('errors.PASSWORD_UNCHANGED') : pwdError" />
      <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg" :disabled="!pwdValid || pwdPending" data-test="setup-password-submit">{{ $t('accountSetup.password.submit') }}</button>
    </form>
  </section>

  <section v-if="needsTwoFactor || tfStep === 'codes'" class="flex flex-col gap-4" data-test="setup-two-factor">
    <div class="flex flex-col gap-1">
      <h2 class="rmm-h2 text-section!">{{ $t('accountSetup.twoFactor.title') }}</h2>
      <p class="m-0 text-ui text-(--text-2)">{{ $t('accountSetup.twoFactor.description') }}</p>
    </div>
    <!-- Le mot de passe d'abord s'il doit changer : l'activation demande le mot de passe en vigueur. -->
    <p v-if="needsPassword" class="m-0 text-ui text-(--text-3)" data-test="setup-two-factor-after-password">{{ $t('accountSetup.twoFactor.afterPassword') }}</p>
    <form v-else-if="tfStep === 'password'" class="flex flex-col gap-4" novalidate @submit.prevent="startTwoFactor">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('accountSetup.twoFactor.password') }}</span>
        <input v-model="tfPassword" type="password" autocomplete="current-password" class="rmm-input rmm-input--lg" data-test="setup-two-factor-password">
      </label>
      <FormError :message="tfError" />
      <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg" :disabled="!tfPassword || tfPending" data-test="setup-two-factor-start">{{ $t('common.continue') }}</button>
    </form>
    <form v-else-if="tfStep === 'scan'" class="flex flex-col gap-4" novalidate @submit.prevent="verifyTwoFactor">
      <p class="m-0 text-ui">{{ $t('accountSetup.twoFactor.scan') }}</p>
      <!-- eslint-disable-next-line vue/no-v-html -- SVG généré localement par uqr depuis l'URI TOTP -->
      <div class="self-center size-44 bg-white p-2 rounded-(--radius-sm)" data-test="setup-two-factor-qr" v-html="qrSvg" />
      <div class="flex flex-col gap-1">
        <span class="rmm-label">{{ $t('accountSetup.twoFactor.key') }}</span>
        <code class="font-mono text-ui break-all" data-test="setup-two-factor-key">{{ manualKey }}</code>
      </div>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.twoFactor.codeLabel') }}</span>
        <input v-model="tfCode" inputmode="numeric" maxlength="6" autocomplete="one-time-code" :placeholder="$t('auth.twoFactor.codePlaceholder')" class="rmm-input rmm-input--lg font-mono" data-test="setup-two-factor-code">
      </label>
      <FormError :message="tfError" />
      <button type="submit" class="rmm-btn rmm-btn--primary rmm-btn--lg" :disabled="tfCode.replace(/\D/g, '').length !== 6 || tfPending" data-test="setup-two-factor-verify">{{ $t('accountSetup.twoFactor.activate') }}</button>
    </form>
    <div v-else class="flex flex-col gap-4">
      <p class="m-0 text-ui">{{ $t('accountSetup.twoFactor.codes') }}</p>
      <ul class="m-0 p-3 list-none grid grid-cols-2 gap-1.5 rounded-(--radius-sm) bg-(--surface-2) font-mono text-ui" data-test="setup-backup-codes">
        <li v-for="c in tfCodes" :key="c">{{ c }}</li>
      </ul>
      <button type="button" class="rmm-btn" @click="downloadCodes"><RmmIcon name="download" :size="18" />{{ $t('accountSetup.twoFactor.download') }}</button>
      <button type="button" class="rmm-btn rmm-btn--primary rmm-btn--lg" data-test="setup-continue" @click="refreshSession">{{ $t('accountSetup.continue') }}</button>
    </div>
  </section>

  <!-- À l'étape des codes de secours, « Accéder à la console » est déjà le nouvel essai. -->
  <ErrorState v-if="sessionError && refreshFailed && tfStep !== 'codes'" compact :title="sessionError" data-test="setup-refresh-error" @retry="refreshSession" />
  <FormError v-else :message="sessionError" />
  <button type="button" class="self-start bg-transparent border-0 p-0 text-ui text-(--accent-strong) cursor-pointer hover:underline" data-test="setup-sign-out" @click="signOut">{{ $t('accountSetup.signOut') }}</button>
</template>
