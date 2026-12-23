<script setup lang="ts">
// Paramètres › Sécurité (maquette) : mot de passe, application d'authentification (activation : écart
// E13), codes de secours. Les clés d'accès et la liste des sessions ne sont pas livrées (écart E8).
import { renderSVG } from 'uqr'

import { authClient } from '~/utils/auth-client'
import { authErrorKey, authExceptionKey } from '~/utils/auth-errors'

const { t } = useI18n()
const toast = useToast()
const { session } = useConsole()

useBreadcrumbs(['nav.settings', 'settings.nav.security'])
useHead({ title: () => t('settings.nav.security') })

const twoFactorEnabled = computed(() => (session.value.data?.user as { twoFactorEnabled?: boolean | null } | undefined)?.twoFactorEnabled === true)

function done(key: string) {
  toast.add({ title: t(key), icon: 'i-material-symbols-check-circle-outline-rounded' })
  // L'état de la double authentification est porté par la session : on la relit.
  void session.value.refetch?.()
}

// Mot de passe (boîte « Modifier le mot de passe » de la maquette).
const pwdOpen = ref(false)
const pwd = reactive({ current: '', next: '', confirm: '', revokeOthers: true })
const pwdError = ref<string | null>(null)
const pwdPending = ref(false)
const strength = computed(() => {
  const v = pwd.next
  return [v.length >= 12, /[A-Z]/.test(v) && /[a-z]/.test(v), /\d/.test(v), /[^A-Za-z0-9]/.test(v)].filter(Boolean).length
})
const pwdValid = computed(() => !!pwd.current && pwd.next.length >= 12 && strength.value >= 3 && pwd.next === pwd.confirm)

function openPassword() {
  Object.assign(pwd, { current: '', next: '', confirm: '', revokeOthers: true })
  pwdError.value = null
  pwdOpen.value = true
}

async function changePassword() {
  if (!pwdValid.value) return
  pwdPending.value = true
  pwdError.value = null
  try {
    const { error } = await authClient.changePassword({ currentPassword: pwd.current, newPassword: pwd.next, revokeOtherSessions: pwd.revokeOthers })
    if (error) {
      pwdError.value = t(authErrorKey(error))
      return
    }
    pwdOpen.value = false
    done('settings.security.password.changed')
  } catch (e) {
    pwdError.value = t(authExceptionKey(e))
  } finally {
    pwdPending.value = false
  }
}

// Double authentification : mot de passe → QR et clé → code à 6 chiffres → codes de secours.
const tfOpen = ref(false)
const tfStep = ref<'password' | 'scan' | 'codes'>('password')
const tfMode = ref<'enable' | 'disable' | 'codes'>('enable')
const tfPassword = ref('')
const tfCode = ref('')
const tfUri = ref('')
const tfCodes = ref<string[]>([])
const tfError = ref<string | null>(null)
const tfPending = ref(false)

const qrSvg = computed(() => (tfUri.value ? renderSVG(tfUri.value, { border: 1 }) : ''))
const manualKey = computed(() => {
  try {
    const secret = new URL(tfUri.value).searchParams.get('secret') ?? ''
    return secret.replace(/(.{4})/g, '$1 ').trim()
  } catch {
    return ''
  }
})

function openTwoFactor(mode: 'enable' | 'disable' | 'codes') {
  tfMode.value = mode
  tfStep.value = 'password'
  tfPassword.value = ''
  tfCode.value = ''
  tfUri.value = ''
  tfCodes.value = []
  tfError.value = null
  tfOpen.value = true
}

const tfTitle = computed(() =>
  tfMode.value === 'disable' ? t('settings.security.twoFactor.disableTitle') : tfMode.value === 'codes' ? t('settings.security.codes.title') : t('settings.security.twoFactor.enableTitle'),
)
const tfPrimary = computed(() => {
  if (tfStep.value === 'codes') return t('settings.security.codes.saved')
  if (tfStep.value === 'scan') return t('settings.security.twoFactor.activate')
  return tfMode.value === 'disable' ? t('settings.security.twoFactor.disable') : t('common.continue')
})
const tfDisabled = computed(() => {
  if (tfPending.value) return true
  if (tfStep.value === 'password') return !tfPassword.value
  if (tfStep.value === 'scan') return tfCode.value.replace(/\D/g, '').length !== 6
  return false
})

async function twoFactorNext() {
  tfError.value = null
  if (tfStep.value === 'codes') {
    tfOpen.value = false
    return
  }
  tfPending.value = true
  try {
    if (tfStep.value === 'password') {
      if (tfMode.value === 'enable') {
        const { data, error } = await authClient.twoFactor.enable({ password: tfPassword.value })
        if (error || !data || !('totpURI' in data)) {
          tfError.value = t(authErrorKey(error))
          return
        }
        tfUri.value = data.totpURI
        tfCodes.value = data.backupCodes
        tfStep.value = 'scan'
      } else if (tfMode.value === 'disable') {
        const { error } = await authClient.twoFactor.disable({ password: tfPassword.value })
        if (error) {
          tfError.value = t(authErrorKey(error))
          return
        }
        tfOpen.value = false
        done('settings.security.twoFactor.disabled')
      } else {
        const { data, error } = await authClient.twoFactor.generateBackupCodes({ password: tfPassword.value })
        if (error || !data) {
          tfError.value = t(authErrorKey(error))
          return
        }
        tfCodes.value = data.backupCodes
        tfStep.value = 'codes'
      }
      return
    }
    const { error } = await authClient.twoFactor.verifyTotp({ code: tfCode.value.replace(/\D/g, '') })
    if (error) {
      tfError.value = t(authErrorKey(error))
      return
    }
    tfStep.value = 'codes'
    done('settings.security.twoFactor.enabled')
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
</script>

<template>
  <SettingsShell>
    <SettingsCard :title="$t('settings.security.password.title')">
      <SettingsRow first :label="$t('settings.security.password.title')" :description="$t('settings.security.password.description')">
        <button type="button" class="rmm-btn h-9!" @click="openPassword">{{ $t('settings.security.password.change') }}</button>
      </SettingsRow>
    </SettingsCard>

    <SettingsCard :title="$t('settings.security.twoFactor.title')" :description="$t('settings.security.twoFactor.description')">
      <SettingsRow first icon="phonelink-lock" :label="$t('settings.security.twoFactor.app')" :description="twoFactorEnabled ? $t('settings.security.twoFactor.appOn') : $t('settings.security.twoFactor.appOff')">
        <template #badge>
          <span class="rmm-pill h-[22px]! px-2! text-caption! font-semibold!" :class="twoFactorEnabled ? 'bg-(--ok-soft) text-(--ok)' : 'bg-(--surface-2) text-(--text-2)'">
            {{ twoFactorEnabled ? $t('users.twoFactor.on') : $t('users.twoFactor.off') }}
          </span>
        </template>
        <button v-if="!twoFactorEnabled" type="button" class="rmm-btn h-9!" @click="openTwoFactor('enable')">{{ $t('settings.security.twoFactor.enable') }}</button>
        <button v-else type="button" class="rmm-btn h-9! text-(--err)!" @click="openTwoFactor('disable')">{{ $t('settings.security.twoFactor.disable') }}</button>
      </SettingsRow>
      <SettingsRow v-if="twoFactorEnabled" icon="password" :label="$t('settings.security.codes.title')" :description="$t('settings.security.codes.description')">
        <button type="button" class="rmm-btn h-9!" @click="openTwoFactor('codes')">{{ $t('settings.security.codes.regenerate') }}</button>
      </SettingsRow>
    </SettingsCard>

    <RmmModal v-model:open="pwdOpen" icon="lock-reset" width="480px" :title="$t('settings.security.password.modalTitle')" :primary-label="$t('settings.security.password.submit')" :primary-disabled="!pwdValid || pwdPending" @primary="changePassword">
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('settings.security.password.current') }}</span>
        <input v-model="pwd.current" type="password" autocomplete="current-password" class="rmm-input">
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.fields.newPassword') }}</span>
        <input v-model="pwd.next" type="password" autocomplete="new-password" class="rmm-input">
        <span class="text-small" :class="!pwd.next ? 'text-(--text-3)' : strength >= 3 ? 'text-(--ok)' : 'text-(--warn)'">
          {{ !pwd.next ? $t('auth.fields.passwordHint') : $t('settings.security.password.strength', { level: $t(`settings.security.password.levels.${strength}`) }) }}
        </span>
      </label>
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('auth.fields.confirmPassword') }}</span>
        <input v-model="pwd.confirm" type="password" autocomplete="new-password" class="rmm-input">
        <span v-if="pwd.confirm && pwd.confirm !== pwd.next" class="text-small text-(--err)">{{ $t('auth.reset.mismatch') }}</span>
      </label>
      <label class="flex items-center gap-4 cursor-pointer">
        <span class="flex-1 rmm-label">{{ $t('settings.security.password.revokeOthers') }}</span>
        <USwitch v-model="pwd.revokeOthers" :aria-label="$t('settings.security.password.revokeOthers')" />
      </label>
      <FormError :message="pwdError" />
    </RmmModal>

    <RmmModal
      v-model:open="tfOpen"
      :icon="tfStep === 'codes' ? 'password' : 'phonelink-lock'"
      :danger="tfMode === 'disable'"
      width="520px"
      :title="tfTitle"
      :description="tfStep === 'codes' ? $t('settings.security.codes.modalDescription') : undefined"
      :primary-label="tfPrimary"
      :primary-disabled="tfDisabled"
      :hide-cancel="tfStep === 'codes'"
      @primary="twoFactorNext"
    >
      <label v-if="tfStep === 'password'" class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ $t('settings.security.twoFactor.passwordPrompt') }}</span>
        <input v-model="tfPassword" type="password" autocomplete="current-password" class="rmm-input">
      </label>
      <template v-else-if="tfStep === 'scan'">
        <div class="flex gap-5 items-center flex-wrap">
          <!-- eslint-disable-next-line vue/no-v-html -- SVG généré localement par uqr à partir de l'URI TOTP -->
          <div class="p-2.5 bg-white rounded-(--radius-sm) border border-(--border) size-[150px] [&_svg]:size-full" v-html="qrSvg" />
          <div class="flex-1 min-w-[180px] flex flex-col gap-2 text-ui text-(--text-2)">
            <span>{{ $t('settings.security.twoFactor.scan') }}</span>
            <code class="font-mono text-body text-(--text) tracking-[0.06em] break-all">{{ manualKey }}</code>
          </div>
        </div>
        <label class="flex flex-col gap-1.5">
          <span class="rmm-label">{{ $t('auth.twoFactor.codeLabel') }}</span>
          <input v-model="tfCode" inputmode="numeric" maxlength="6" autocomplete="one-time-code" :placeholder="$t('auth.twoFactor.codePlaceholder')" class="rmm-input font-mono">
        </label>
      </template>
      <template v-else>
        <div class="grid grid-cols-2 gap-2.5 p-[18px] rounded-(--radius-sm) bg-(--surface-2) font-mono text-lead text-center">
          <span v-for="c in tfCodes" :key="c">{{ c }}</span>
        </div>
        <div class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--accent-soft) text-ui">
          <RmmIcon name="info" :size="18" class="text-(--accent-strong)" /><span>{{ $t('settings.security.codes.keep') }}</span>
        </div>
        <button type="button" class="rmm-btn self-start" @click="downloadCodes">{{ $t('settings.security.codes.download') }}</button>
      </template>
      <FormError :message="tfError" />
    </RmmModal>
  </SettingsShell>
</template>
