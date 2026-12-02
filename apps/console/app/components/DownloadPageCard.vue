<script setup lang="ts">
// Paramètres › Politiques : page publique de téléchargement de l'agent Android de l'organisation (ADR 0027).
// Réservée à owner et admin (`manage_download_page`) : la carte n'apparaît pas pour les autres rôles, le
// lien de la page donnant accès au fichier. Activer ou couper la page, copier ou scanner son lien, le
// régénérer (l'ancien cesse aussitôt de fonctionner), définir ou retirer un mot de passe. Le mot de passe
// n'est jamais relu : le serveur dit seulement s'il en existe un. Chaque changement est audité.
import { renderSVG } from 'uqr'

import { apiErrorKey } from '~/utils/api-errors'
import { latestAndroidApk, type PublishedFile } from '~/utils/install-command'

const { t } = useI18n()
const api = useRmmClient()
const toast = useToast()
const { can, status: meStatus } = useRmmMe()

interface PageState {
  enabled: boolean
  path?: string | null
  password_set: boolean
}

const canManage = computed(() => meStatus.value === 'success' && can('manage_download_page'))
const page = ref<PageState | null>(null)
const hasApk = ref<boolean | null>(null)
const state = ref<'pending' | 'success' | 'error'>('pending')
const saving = ref(false)
const password = ref('')
const confirmRegenerate = ref(false)
const copied = ref(false)

const url = computed(() => (page.value?.path ? new URL(page.value.path, window.location.origin).toString() : null))
const qrSvg = computed(() => (url.value && page.value?.enabled ? renderSVG(url.value, { border: 1 }) : ''))

async function load() {
  try {
    const { data, error } = await api.GET('/download-page')
    if (error || !data) {
      state.value = 'error'
      return
    }
    page.value = data
    state.value = 'success'
  } catch {
    state.value = 'error'
    return
  }
  // L'APK proposé par la page : sans lui, la page dit seulement qu'aucune version n'est disponible.
  try {
    const { data } = await api.GET('/agent-releases', { params: { query: { include_retired: false } } })
    hasApk.value = data ? latestAndroidApk(data.items as PublishedFile[]) !== null : null
  } catch {
    hasApk.value = null
  }
}

watch(
  canManage,
  (allowed) => {
    if (allowed && state.value === 'pending') void load()
  },
  { immediate: true },
)

type Body = { enabled: boolean; password?: string; remove_password?: boolean }

async function save(body: Body, toastKey: string) {
  if (!canManage.value || saving.value) return
  saving.value = true
  try {
    const { data, error } = await api.PUT('/download-page', { body })
    if (error || !data) {
      toast.add({ title: t(apiErrorKey(error)), color: 'error' })
      return
    }
    page.value = data
    toast.add({ title: t(toastKey), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch (e) {
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    saving.value = false
  }
}

async function changeEnabled(value: boolean) {
  if (value === page.value?.enabled) return
  await save({ enabled: value }, value ? 'downloadPage.settings.enabledToast' : 'downloadPage.settings.disabledToast')
}

async function setPassword() {
  if (password.value.length < 8) return
  const value = password.value
  password.value = ''
  await save({ enabled: page.value?.enabled ?? false, password: value }, 'downloadPage.settings.passwordSetToast')
}

async function removePassword() {
  await save({ enabled: page.value?.enabled ?? false, remove_password: true }, 'downloadPage.settings.passwordRemovedToast')
}

async function regenerate() {
  if (!confirmRegenerate.value) {
    confirmRegenerate.value = true
    return
  }
  confirmRegenerate.value = false
  if (!canManage.value || saving.value) return
  saving.value = true
  try {
    const { data, error } = await api.POST('/download-page/regenerate')
    if (error || !data) {
      toast.add({ title: t(apiErrorKey(error)), color: 'error' })
      return
    }
    page.value = data
    copied.value = false
    toast.add({ title: t('downloadPage.settings.regeneratedToast'), icon: 'i-material-symbols-check-circle-outline-rounded' })
  } catch (e) {
    toast.add({ title: t(apiErrorKey(e)), color: 'error' })
  } finally {
    saving.value = false
  }
}

async function copyLink() {
  if (!url.value) return
  try {
    await navigator.clipboard.writeText(url.value)
    copied.value = true
  } catch {
    copied.value = false
  }
}
</script>

<template>
  <SettingsCard v-if="canManage" :title="$t('downloadPage.settings.title')" :description="$t('downloadPage.settings.description')" data-test="download-page-card">
    <div v-if="state === 'error'" class="py-6 text-center text-(--text-2)" data-test="download-page-error">
      {{ $t('downloadPage.settings.loadError') }}
      <button type="button" class="rmm-btn ml-3" @click="load">{{ $t('common.retry') }}</button>
    </div>
    <div v-else-if="state === 'pending' || !page" class="py-6 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
    <template v-else>
      <SettingsRow
        first
        icon="download"
        :label="$t('downloadPage.settings.label')"
        :description="page.enabled ? $t('downloadPage.settings.on') : $t('downloadPage.settings.off')"
      >
        <USwitch
          :model-value="page.enabled"
          :disabled="saving"
          :aria-label="$t('downloadPage.settings.label')"
          data-test="download-page-switch"
          @update:model-value="changeEnabled"
        />
      </SettingsRow>

      <div v-if="page.enabled && url" class="flex gap-4 items-start flex-wrap py-4 border-t border-(--border)">
        <div class="flex-none p-2 bg-white rounded-(--radius-sm) border border-(--border) size-[130px] [&_svg]:size-full" data-test="download-page-qr" v-html="qrSvg" />
        <div class="flex-1 min-w-[240px] flex flex-col gap-2 text-[13px]">
          <span class="rmm-label">{{ $t('downloadPage.settings.link') }}</span>
          <div class="flex gap-2 items-center">
            <code class="flex-1 min-w-0 px-2.5 py-1.5 rounded-(--radius-sm) bg-(--surface-2) font-mono text-[11.5px] break-all select-all" data-test="download-page-url">{{ url }}</code>
            <button type="button" class="rmm-btn" :title="$t('parc.copy')" data-test="download-page-copy" @click="copyLink"><RmmIcon :name="copied ? 'check' : 'content-copy'" :size="18" /></button>
          </div>
          <span v-if="hasApk === false" class="text-(--warn)" data-test="download-page-no-apk">{{ $t('downloadPage.settings.noApk') }}</span>
          <div class="flex gap-2 items-center flex-wrap">
            <button type="button" class="rmm-btn" :disabled="saving" data-test="download-page-regenerate" @click="regenerate">
              {{ confirmRegenerate ? $t('downloadPage.settings.regenerateConfirm') : $t('downloadPage.settings.regenerate') }}
            </button>
            <button v-if="confirmRegenerate" type="button" class="rmm-btn" data-test="download-page-regenerate-cancel" @click="confirmRegenerate = false">{{ $t('common.cancel') }}</button>
          </div>
          <span v-if="confirmRegenerate" class="text-xs text-(--text-3)">{{ $t('downloadPage.settings.regenerateHelp') }}</span>
        </div>
      </div>

      <SettingsRow
        icon="password"
        :label="$t('downloadPage.settings.passwordLabel')"
        :description="page.password_set ? $t('downloadPage.settings.passwordOn') : $t('downloadPage.settings.passwordOff')"
        data-test="download-page-password-row"
      >
        <button v-if="page.password_set" type="button" class="rmm-btn" :disabled="saving" data-test="download-page-password-remove" @click="removePassword">
          {{ $t('downloadPage.settings.passwordRemove') }}
        </button>
      </SettingsRow>
      <form class="flex gap-2 items-center flex-wrap pb-3" @submit.prevent="setPassword">
        <input
          v-model="password"
          type="password"
          autocomplete="new-password"
          minlength="8"
          maxlength="128"
          :placeholder="$t('downloadPage.settings.passwordPlaceholder')"
          :aria-label="$t('downloadPage.settings.passwordLabel')"
          class="rmm-input flex-1 min-w-[200px]"
          data-test="download-page-password"
        >
        <button type="submit" class="rmm-btn" :disabled="saving || password.length < 8" data-test="download-page-password-set">
          {{ page.password_set ? $t('downloadPage.settings.passwordChange') : $t('downloadPage.settings.passwordSet') }}
        </button>
      </form>

      <div class="flex flex-col gap-2 pb-4 text-[13px] text-(--text-2)">
        <p class="m-0" data-test="download-page-scope">{{ $t('downloadPage.settings.scope') }}</p>
        <p class="m-0">{{ $t('downloadPage.settings.ipNote') }}</p>
      </div>
    </template>
  </SettingsCard>
</template>
