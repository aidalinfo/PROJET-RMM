<script setup lang="ts">
// Installer l'agent sur un poste (ADR 0015), affiché après la création d'un jeton d'enrôlement : choix
// du système → téléchargement de la dernière version publiée pour ce système (empreinte SHA-256
// affichée et vérifiée dans le navigateur avant l'enregistrement) et commande d'installation propre
// au système. Le jeton n'est jamais dans la commande : elle le lit au clavier (utils/install-command.ts).
// Le guide pas à pas du système (aide, ADR 0016) s'ouvre dans un nouvel onglet : la boîte, qui montre le
// jeton une seule fois, reste ouverte.
import { INSTALL_GUIDES } from '@rmm/user-docs'

import { useReleaseDownloader } from '~/composables/useReleaseDownloader'
import { saveBlob } from '~/utils/event-log-query'
import { buildTargetInstallCommand, buildVerifyCommand, INSTALL_TARGETS, type InstallInfo, latestFor, type PublishedFile } from '~/utils/install-command'
import { formatBytes } from '~/utils/parc-format'
import { userDocPath } from '~/utils/user-docs'

const props = defineProps<{ install: InstallInfo }>()

const { t, locale } = useI18n()
const api = useRmmClient()
const downloader = useReleaseDownloader()

const targetKey = ref<string>(INSTALL_TARGETS[0]!.key)
const target = computed(() => INSTALL_TARGETS.find((x) => x.key === targetKey.value) ?? INSTALL_TARGETS[0]!)

const releases = ref<PublishedFile[]>([])
const releasesState = ref<'pending' | 'success' | 'error'>('pending')
onMounted(async () => {
  try {
    const { data, error } = await api.GET('/agent-releases', { params: { query: { include_retired: false } } })
    releases.value = error || !data ? [] : (data.items as PublishedFile[])
    releasesState.value = error || !data ? 'error' : 'success'
  } catch {
    releases.value = []
    releasesState.value = 'error'
  }
})

const release = computed(() => latestFor(releases.value, target.value))
const command = computed(() => buildTargetInstallCommand(props.install, target.value, release.value?.file_name ?? null, t('enrollment.install.tokenPrompt')))
const verify = computed(() => (release.value ? buildVerifyCommand(target.value.os, release.value.file_name) : null))

const downloading = ref(false)
const downloadError = ref<string | null>(null)
const copied = ref<'command' | 'verify' | null>(null)
watch(targetKey, () => {
  downloadError.value = null
  copied.value = null
})

async function download() {
  const r = release.value
  if (!r || downloading.value) return
  downloadError.value = null
  if (!downloader) {
    downloadError.value = t('enrollment.install.download.errors.generic')
    return
  }
  downloading.value = true
  try {
    const result = await downloader(r)
    if (result.ok) saveBlob(result.blob, r.file_name)
    else downloadError.value = t(`enrollment.install.download.errors.${result.reason}`)
  } finally {
    downloading.value = false
  }
}

async function copy(kind: 'command' | 'verify') {
  const text = kind === 'command' ? command.value : verify.value
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    copied.value = kind
  } catch {
    copied.value = null
  }
}
</script>

<template>
  <div class="flex flex-col gap-3" data-test="agent-install">
    <label class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('enrollment.install.system') }}</span>
      <select v-model="targetKey" class="rmm-input cursor-pointer" data-test="install-target">
        <option v-for="x in INSTALL_TARGETS" :key="x.key" :value="x.key">{{ $t(`enrollment.install.targets.${x.key}`) }}</option>
      </select>
    </label>

    <div v-if="release" class="flex flex-col gap-2 px-3.5 py-3 rounded-(--radius-sm) bg-(--surface-2) text-[13px]" data-test="install-release">
      <div class="flex items-center gap-3">
        <div class="flex-1 min-w-0">
          <div class="font-medium break-all" data-test="install-file">{{ release.file_name }}</div>
          <div class="text-xs text-(--text-3)">{{ $t('enrollment.install.download.meta', { version: release.version, size: formatBytes(release.size_bytes, locale) }) }}</div>
        </div>
        <button type="button" class="rmm-btn" :disabled="downloading" data-test="install-download" @click="download">
          <RmmIcon name="download" :size="18" />{{ downloading ? $t('enrollment.install.download.pending') : $t('enrollment.install.download.action') }}
        </button>
      </div>
      <div class="flex flex-col gap-0.5">
        <span class="text-xs text-(--text-3)">{{ $t('enrollment.install.download.sha256') }}</span>
        <code class="font-mono text-[12px] break-all select-all" data-test="install-sha256">{{ release.sha256 }}</code>
      </div>
      <FormError :message="downloadError" />
    </div>
    <div v-else-if="releasesState !== 'pending'" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-[13px]" data-test="install-no-release">
      <RmmIcon name="warning" :size="18" class="text-(--warn)" />
      <span>{{ releasesState === 'error' ? $t('enrollment.install.download.loadError') : $t('enrollment.install.download.none') }}</span>
    </div>

    <div class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t(`enrollment.install.title.${target.os}`) }}</span>
      <template v-if="command">
        <div class="relative rounded-(--radius-sm) bg-(--term-bg) text-[oklch(0.92_0.01_260)]">
          <pre class="m-0 px-3.5 py-3 pr-12 font-mono text-[12.5px] whitespace-pre-wrap break-all" data-test="install-command">{{ command }}</pre>
          <button type="button" class="absolute top-2 right-2 size-8 grid place-items-center rounded-(--radius-sm) bg-transparent text-inherit cursor-pointer hover:bg-[oklch(1_0_0/.08)]" :title="$t('parc.copy')" data-test="copy-command" @click="copy('command')">
            <RmmIcon :name="copied === 'command' ? 'check' : 'content-copy'" :size="18" />
          </button>
        </div>
        <span class="text-xs text-(--text-3)" data-test="install-help">{{ release || target.os !== 'linux' ? $t(`enrollment.install.help.${target.os}`) : $t('enrollment.install.help.linuxNoPackage') }}</span>
      </template>
      <div v-else role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-[13px]" data-test="install-missing">
        <RmmIcon name="error" :size="18" class="text-(--err)" />
        <span>{{ $t('enrollment.install.missing') }}</span>
      </div>
    </div>

    <div v-if="verify" class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('enrollment.install.verify') }}</span>
      <div class="flex gap-2">
        <code class="flex-1 min-w-0 px-3 py-2 rounded-(--radius-sm) bg-(--surface-2) font-mono text-[12px] break-all select-all" data-test="install-verify">{{ verify }}</code>
        <button type="button" class="rmm-btn" data-test="copy-verify" @click="copy('verify')"><RmmIcon :name="copied === 'verify' ? 'check' : 'content-copy'" :size="18" /></button>
      </div>
    </div>

    <NuxtLink :to="userDocPath(INSTALL_GUIDES[target.os])" target="_blank" rel="noopener" class="self-start inline-flex items-center gap-1.5 text-[13px]" data-test="install-guide">
      <RmmIcon name="open-in-new" :size="16" />{{ $t('enrollment.install.guide') }}
    </NuxtLink>
  </div>
</template>
