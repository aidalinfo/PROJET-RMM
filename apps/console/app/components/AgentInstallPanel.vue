<script setup lang="ts">
// Installer l'agent sur un poste (ADR 0015), affiché après la création d'un jeton d'enrôlement : système
// choisi dans la fenêtre (liste « Système du poste », qui propose aussi Android) → téléchargement de la dernière version publiée pour ce système (empreinte SHA-256
// affichée et vérifiée dans le navigateur avant l'enregistrement) et commande d'installation propre
// au système. Le jeton n'est jamais dans la commande : elle le lit au clavier (utils/install-command.ts).
// Le guide pas à pas du système (aide, ADR 0016) s'ouvre dans un nouvel onglet : la boîte, qui montre le
// jeton une seule fois, reste ouverte.
import { INSTALL_GUIDES } from '@rmm/user-docs'

import { useReleaseDownloader } from '~/composables/useReleaseDownloader'
import { saveBlob } from '~/utils/event-log-query'
import { buildImportCommand, buildScriptedInstallCommand, buildTargetInstallCommand, buildVerifyCommand, deriveApiUrl, INSTALL_TARGETS, type InstallInfo, latestFor, type PublishedFile, TOKEN_FILE_PATHS } from '~/utils/install-command'
import { formatBytes } from '~/utils/parc-format'
import { userDocPath } from '~/utils/user-docs'

const props = defineProps<{ install: InstallInfo; targetKey: string }>()

const { t, locale } = useI18n()
const api = useRmmClient()
const { me } = useRmmMe()
const runtimeConfig = useRuntimeConfig()
const downloader = useReleaseDownloader()

const target = computed(() => INSTALL_TARGETS.find((x) => x.key === props.targetKey) ?? INSTALL_TARGETS[0]!)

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
// Variante sans saisie pour un déploiement scripté (GPO, Intune, Ansible, MDM) : jeton lu dans un fichier.
// Affichée seulement une fois le catalogue lu : avant, ou s'il est illisible, l'empreinte à contrôler est inconnue (#299).
const scriptedCommand = computed(() => releasesState.value !== 'success' ? null : buildScriptedInstallCommand(props.install, target.value, release.value, {
  tokenFolder: t('enrollment.install.scripted.errors.tokenFolder'),
  folderExists: t('enrollment.install.scripted.errors.folderExists'),
  hashMismatch: t('enrollment.install.scripted.errors.hashMismatch'),
  installFailed: t('enrollment.install.scripted.errors.installFailed'),
}))
const tokenFile = computed(() => TOKEN_FILE_PATHS[target.value.os])

// Catalogue vide : l'administrateur de l'instance importe les releases publiques ; l'URL de l'API est celle de
// la console en cours (jamais écrite en dur).
const isInstanceAdmin = computed(() => me.value?.instance_admin === true)
const importCommand = computed(() => {
  const origin = typeof window === 'undefined' ? '' : window.location.origin
  return buildImportCommand(deriveApiUrl(String(runtimeConfig.public.rmmApiBase ?? ''), origin), t('enrollment.install.import.jwtPrompt'))
})
const verify = computed(() => (release.value ? buildVerifyCommand(target.value.os, release.value.file_name) : null))

const downloading = ref(false)
const downloadError = ref<string | null>(null)
const copied = ref<'command' | 'verify' | 'scripted' | 'import' | null>(null)
watch(() => props.targetKey, () => {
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

async function copy(kind: 'command' | 'verify' | 'scripted' | 'import') {
  const text = { command: command.value, verify: verify.value, scripted: scriptedCommand.value, import: importCommand.value }[kind]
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
    <div v-if="release" class="flex flex-col gap-2 px-3.5 py-3 rounded-(--radius-sm) bg-(--surface-2) text-ui" data-test="install-release">
      <div class="flex items-center gap-3">
        <div class="flex-1 min-w-0">
          <div class="font-medium break-all" data-test="install-file">{{ release.file_name }}</div>
          <div class="text-small text-(--text-3)">{{ $t('enrollment.install.download.meta', { version: release.version, size: formatBytes(release.size_bytes, locale) }) }}</div>
        </div>
        <button type="button" class="rmm-btn" :disabled="downloading" data-test="install-download" @click="download">
          <RmmIcon name="download" :size="18" />{{ downloading ? $t('enrollment.install.download.pending') : $t('enrollment.install.download.action') }}
        </button>
      </div>
      <div class="flex flex-col gap-0.5">
        <span class="text-small text-(--text-3)">{{ $t('enrollment.install.download.sha256') }}</span>
        <code class="font-mono text-small break-all select-all" data-test="install-sha256">{{ release.sha256 }}</code>
      </div>
      <FormError :message="downloadError" />
    </div>
    <div v-else-if="releasesState !== 'pending'" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="install-no-release">
      <RmmIcon name="warning" :size="18" class="text-(--warn)" />
      <div class="flex flex-col gap-2 min-w-0">
        <span data-test="install-no-release-text">{{ releasesState === 'error' ? $t('enrollment.install.download.loadError') : isInstanceAdmin ? $t('enrollment.install.download.noneAdmin') : $t('enrollment.install.download.noneMember') }}</span>
        <template v-if="releasesState !== 'error' && isInstanceAdmin && importCommand">
          <span class="text-small text-(--text-2)">{{ $t('enrollment.install.import.help') }}</span>
          <div class="relative rounded-(--radius-sm) bg-(--term-bg) text-(--term-text)">
            <pre class="m-0 px-3.5 py-3 pr-12 font-mono text-small whitespace-pre-wrap break-all" data-test="import-command">{{ importCommand }}</pre>
            <button type="button" class="absolute top-2 right-2 rmm-icon-btn grid place-items-center rounded-(--radius-sm) bg-transparent text-inherit cursor-pointer hover:bg-(--term-surface)" :title="$t('parc.copy')" data-test="copy-import" @click="copy('import')">
              <RmmIcon :name="copied === 'import' ? 'check' : 'content-copy'" :size="18" />
            </button>
          </div>
          <ul class="m-0 pl-5 text-small text-(--text-2) list-disc flex flex-col gap-0.5" data-test="import-prereq">
            <li>{{ $t('enrollment.install.import.prereqRepo') }}</li>
            <li>{{ $t('enrollment.install.import.prereqNode') }}</li>
            <li data-test="import-token-help">{{ $t('enrollment.install.import.tokenHelp') }}</li>
          </ul>
          <span class="text-small text-(--text-3)" data-test="import-doc">{{ $t('enrollment.install.import.doc') }}</span>
        </template>
      </div>
    </div>

    <div class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t(`enrollment.install.title.${target.os}`) }}</span>
      <template v-if="command">
        <div class="relative rounded-(--radius-sm) bg-(--term-bg) text-(--term-text)">
          <pre class="m-0 px-3.5 py-3 pr-12 font-mono text-ui whitespace-pre-wrap break-all" data-test="install-command">{{ command }}</pre>
          <button type="button" class="absolute top-2 right-2 rmm-icon-btn grid place-items-center rounded-(--radius-sm) bg-transparent text-inherit cursor-pointer hover:bg-(--term-surface)" :title="$t('parc.copy')" data-test="copy-command" @click="copy('command')">
            <RmmIcon :name="copied === 'command' ? 'check' : 'content-copy'" :size="18" />
          </button>
        </div>
        <span class="text-small text-(--text-3)" data-test="install-help">{{ release || target.os !== 'linux' ? $t(`enrollment.install.help.${target.os}`) : $t('enrollment.install.help.linuxNoPackage') }}</span>
      </template>
      <div v-else role="alert" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--err-soft) text-ui" data-test="install-missing">
        <RmmIcon name="error" :size="18" class="text-(--err)" />
        <span>{{ $t('enrollment.install.missing') }}</span>
      </div>
    </div>

    <div v-if="command && scriptedCommand" class="flex flex-col gap-1.5" data-test="scripted">
      <span class="rmm-label">{{ $t('enrollment.install.scripted.title') }}</span>
      <div class="relative rounded-(--radius-sm) bg-(--term-bg) text-(--term-text)">
        <pre class="m-0 px-3.5 py-3 pr-12 font-mono text-ui whitespace-pre-wrap break-all" data-test="scripted-command">{{ scriptedCommand }}</pre>
        <button type="button" class="absolute top-2 right-2 rmm-icon-btn grid place-items-center rounded-(--radius-sm) bg-transparent text-inherit cursor-pointer hover:bg-(--term-surface)" :title="$t('parc.copy')" data-test="copy-scripted" @click="copy('scripted')">
          <RmmIcon :name="copied === 'scripted' ? 'check' : 'content-copy'" :size="18" />
        </button>
      </div>
      <span class="text-small text-(--text-3)" data-test="scripted-help">{{ $t('enrollment.install.scripted.help', { file: tokenFile }) }}</span>
    </div>

    <div v-if="verify" class="flex flex-col gap-1.5">
      <span class="rmm-label">{{ $t('enrollment.install.verify') }}</span>
      <div class="flex gap-2">
        <code class="flex-1 min-w-0 px-3 py-2 rounded-(--radius-sm) bg-(--surface-2) font-mono text-small break-all select-all" data-test="install-verify">{{ verify }}</code>
        <button type="button" class="rmm-btn" data-test="copy-verify" @click="copy('verify')"><RmmIcon :name="copied === 'verify' ? 'check' : 'content-copy'" :size="18" /></button>
      </div>
    </div>

    <NuxtLink :to="userDocPath(INSTALL_GUIDES[target.os])" target="_blank" rel="noopener" class="self-start inline-flex items-center gap-1.5 text-ui" data-test="install-guide">
      <RmmIcon name="open-in-new" :size="16" />{{ $t('enrollment.install.guide') }}
    </NuxtLink>
  </div>
</template>
