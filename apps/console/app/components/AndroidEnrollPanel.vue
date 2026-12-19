<script setup lang="ts">
// « Ajouter un téléphone Android » (lot 13, ADR 0020), affiché après la création d'un jeton
// d'enrôlement : deux QR codes à scanner depuis le téléphone.
// 1. Télécharger l'application : lien **sans compte**, à durée et à nombre de téléchargements limités,
//    vers la dernière version Android publiée (`POST /agent-releases/{id}/download-links`), ouvert par
//    l'appareil photo. Le lien n'est créé que sur demande (pas à chaque ouverture du panneau) et se
//    révoque (`POST /agent-download-links/{id}/revoke`, #59).
// 2. Enrôler : contenu `rmm-enroll:v1?url=…&fp=…&token=…` (utils/install-command.ts), lu par
//    l'application. Le jeton n'est que dans ce QR code, montré une seule fois avec la boîte.
// Les QR codes sont dessinés localement (uqr, SVG) : rien ne part vers un service tiers.
import { renderSVG } from 'uqr'

import { apiErrorKey } from '~/utils/api-errors'
import { apkDownloadUrl, buildAndroidEnrollmentUri, type InstallInfo, latestAndroidApk, normalizeFingerprint, type PublishedFile } from '~/utils/install-command'
import { formatBytes, formatDateTime } from '~/utils/parc-format'
import { apiBaseUrl } from '~/utils/rmm-client'

const props = defineProps<{ install: InstallInfo; secret: string }>()

const { t, locale } = useI18n()
const api = useRmmClient()
const { me } = useRmmMe()
const isInstanceAdmin = computed(() => me.value?.instance_admin === true)

const apiBase = apiBaseUrl(String(useRuntimeConfig().public.rmmApiBase ?? ''), window.location.origin)

const release = ref<PublishedFile | null>(null)
const link = ref<{ id: string; url: string; expiresAt: string; maxDownloads: number } | null>(null)
// `idle` : APK trouvé, lien pas encore créé ; `revoked` : le lien montré a été révoqué.
const state = ref<'pending' | 'idle' | 'creating' | 'ready' | 'revoked' | 'none' | 'error'>('pending')
const errorText = ref<string | null>(null)
const copied = ref(false)
const revoking = ref(false)
const revokeError = ref<string | null>(null)

onMounted(async () => {
  try {
    const { data, error } = await api.GET('/agent-releases', { params: { query: { include_retired: false } } })
    if (error || !data) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(error))
      return
    }
    const apk = latestAndroidApk(data.items as PublishedFile[])
    if (!apk) {
      state.value = 'none'
      return
    }
    release.value = apk
    state.value = 'idle'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
})

async function createLink() {
  if (!release.value) return
  state.value = 'creating'
  copied.value = false
  revokeError.value = null
  try {
    const created = await api.POST('/agent-releases/{id}/download-links', { params: { path: { id: release.value.id } }, body: {} })
    const url = created.data ? apkDownloadUrl(apiBase, created.data.path) : null
    if (created.error || !created.data || !url) {
      state.value = 'error'
      errorText.value = t(apiErrorKey(created.error))
      return
    }
    link.value = { id: created.data.id, url, expiresAt: created.data.expires_at, maxDownloads: created.data.max_downloads }
    state.value = 'ready'
  } catch (e) {
    state.value = 'error'
    errorText.value = t(apiErrorKey(e))
  }
}

async function revokeLink() {
  if (!link.value) return
  revoking.value = true
  revokeError.value = null
  try {
    const { error } = await api.POST('/agent-download-links/{id}/revoke', { params: { path: { id: link.value.id } } })
    if (error) {
      revokeError.value = t(apiErrorKey(error))
      return
    }
    link.value = null
    state.value = 'revoked'
  } catch (e) {
    revokeError.value = t(apiErrorKey(e))
  } finally {
    revoking.value = false
  }
}

const enrollUri = computed(() => buildAndroidEnrollmentUri(props.install, props.secret))
const fingerprint = computed(() => normalizeFingerprint(props.install.server_cert_fingerprint))
const enrollSvg = computed(() => (enrollUri.value ? renderSVG(enrollUri.value, { border: 1 }) : ''))
const downloadSvg = computed(() => (link.value ? renderSVG(link.value.url, { border: 1 }) : ''))

async function copyLink() {
  if (!link.value) return
  try {
    await navigator.clipboard.writeText(link.value.url)
    copied.value = true
  } catch {
    copied.value = false
  }
}
</script>

<template>
  <div class="flex flex-col gap-4" data-test="android-enroll">
    <section class="flex flex-col gap-2">
      <span class="rmm-label">{{ $t('enrollment.android.download.title') }}</span>
      <div v-if="state === 'pending'" class="text-ui text-(--text-3)">{{ $t('common.loading') }}</div>
      <div v-else-if="state === 'none'" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="android-no-apk">
        <RmmIcon name="warning" :size="18" class="text-(--warn)" />
        <span data-test="android-no-apk-text">{{ isInstanceAdmin ? $t('enrollment.android.download.noneAdmin') : $t('enrollment.android.download.noneMember') }}</span>
      </div>
      <div v-else-if="state === 'error'" role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-ui" data-test="android-link-error">
        <RmmIcon name="error" :size="18" class="text-(--err)" />
        <span>{{ $t('enrollment.android.download.error') }} <span class="text-(--text-3)">{{ errorText }}</span></span>
      </div>
      <div v-else-if="(state === 'idle' || state === 'creating' || state === 'revoked') && release" class="flex flex-col gap-2 text-ui">
        <span v-if="state === 'revoked'" role="status" class="text-(--text-3)" data-test="android-link-revoked">{{ $t('enrollment.android.download.revoked') }}</span>
        <span>{{ $t('enrollment.android.download.createHelp') }}</span>
        <span class="text-small text-(--text-3)" data-test="android-apk">{{ $t('enrollment.android.download.meta', { file: release.file_name, version: release.version, size: formatBytes(release.size_bytes, locale) }) }}</span>
        <SourceCodeLink target="android" />
        <div>
          <button type="button" class="rmm-btn" :disabled="state === 'creating'" data-test="android-create-link" @click="createLink">{{ $t('enrollment.android.download.create') }}</button>
        </div>
      </div>
      <div v-else-if="link && release" class="flex gap-4 items-start flex-wrap">
        <!-- eslint-disable-next-line vue/no-v-html -- SVG généré localement par uqr à partir du lien -->
        <div class="flex-none p-2 bg-white rounded-(--radius-sm) border border-(--border) size-[150px] [&_svg]:size-full" data-test="android-download-qr" v-html="downloadSvg" />
        <div class="flex-1 min-w-[200px] flex flex-col gap-1.5 text-ui">
          <span>{{ $t('enrollment.android.download.help') }}</span>
          <span class="text-small text-(--text-3)" data-test="android-apk">{{ $t('enrollment.android.download.meta', { file: release.file_name, version: release.version, size: formatBytes(release.size_bytes, locale) }) }}</span>
          <SourceCodeLink target="android" />
          <div class="flex gap-2">
            <code class="flex-1 min-w-0 px-2.5 py-1.5 rounded-(--radius-sm) bg-(--surface-2) font-mono text-small break-all select-all" data-test="android-download-url">{{ link.url }}</code>
            <button type="button" class="rmm-btn" :title="$t('parc.copy')" data-test="android-copy-link" @click="copyLink"><RmmIcon :name="copied ? 'check' : 'content-copy'" :size="18" /></button>
          </div>
          <span class="text-small text-(--text-3)" data-test="android-link-limits">{{ $t('enrollment.android.download.expires', { date: formatDateTime(link.expiresAt, locale), count: link.maxDownloads }) }}</span>
          <span class="text-small text-(--text-3)">{{ $t('enrollment.android.download.sideload') }}</span>
          <div class="flex gap-2 items-center">
            <button type="button" class="rmm-btn" :disabled="revoking" data-test="android-revoke-link" @click="revokeLink">{{ $t('enrollment.android.download.revoke') }}</button>
            <span v-if="revokeError" role="alert" class="text-small text-(--err)" data-test="android-revoke-error">{{ $t('enrollment.android.download.revokeError') }} {{ revokeError }}</span>
          </div>
        </div>
      </div>
    </section>

    <section class="flex flex-col gap-2">
      <span class="rmm-label">{{ $t('enrollment.android.enroll.title') }}</span>
      <div v-if="enrollUri" class="flex gap-4 items-start flex-wrap">
        <!-- eslint-disable-next-line vue/no-v-html -- SVG généré localement par uqr (jeton montré une seule fois) -->
        <div class="flex-none p-2 bg-white rounded-(--radius-sm) border border-(--border) size-[150px] [&_svg]:size-full" data-test="android-enroll-qr" v-html="enrollSvg" />
        <div class="flex-1 min-w-[200px] flex flex-col gap-1.5 text-ui">
          <span>{{ $t('enrollment.android.enroll.help') }}</span>
          <span class="text-small text-(--text-3)">{{ $t('enrollment.android.enroll.fingerprint') }}</span>
          <code class="font-mono text-small break-all select-all" data-test="android-fingerprint">{{ fingerprint }}</code>
        </div>
      </div>
      <div v-else role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-ui" data-test="android-enroll-missing">
        <RmmIcon name="error" :size="18" class="text-(--err)" />
        <span>{{ $t('enrollment.install.missing') }}</span>
      </div>
    </section>
  </div>
</template>
