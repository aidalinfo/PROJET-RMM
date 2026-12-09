<script setup lang="ts">
// Onglet « Fichiers » du détail d'un appareil (lot 6 ; maquette : barre « dossier parent », fil
// d'Ariane, actions Nouveau dossier / Envoyer des fichiers / Télécharger / Supprimer, tableau Nom · Taille ·
// Modifié le, pied « N éléments · M sélectionnés »). Navigation par la liste rendue par l'agent (chemins
// canoniques), transferts par le relais avec progression, reprise après coupure et contrôle d'empreinte
// (utils/file-transfer.ts). Toute opération se fait en `SYSTEM` (seul contexte pris en charge).
import type { Schemas } from '@rmm/api-client'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmCheckbox from '~/components/RmmCheckbox.vue'
import RmmIcon from '~/components/RmmIcon.vue'
import RmmModal from '~/components/RmmModal.vue'
import RmmMoreMenu from '~/components/RmmMoreMenu.vue'
import {
  agentErrorKey,
  downloadFile,
  type FileEntry,
  filesErrorKey,
  type FilesErrorKey,
  formatSize,
  joinPath,
  type TransferDeps,
  type TransferProgress,
  uploadFile,
  validName,
} from '~/utils/file-transfer'
import type { MoreMenuItem } from '~/utils/more-menu'
import { errorCode, useRmmClient } from '~/utils/rmm-client'
import type { WebSocketFactory } from '~/utils/terminal-session'

type Machine = Schemas['MachineDto']
type Listing = Extract<Schemas['FilesResultDto'], { result: 'listing' }>

const props = withDefaults(
  defineProps<{
    machine: Machine
    apiBase: string
    getToken: () => Promise<string>
    createSocket?: WebSocketFactory
    /** Enregistre un fichier récupéré (par défaut : téléchargement du navigateur). */
    saveFile?: (blob: Blob, name: string) => void
  }>(),
  { createSocket: undefined, saveFile: undefined },
)

const { t, locale } = useI18n()
const client = useRmmClient()
const windows = computed(() => props.machine.os_family === 'windows')
const units = computed(() => [t('files.units.b'), t('files.units.kb'), t('files.units.mb'), t('files.units.gb'), t('files.units.tb')])

const listing = ref<Listing | null>(null)
const loading = ref(false)
const listError = ref<string | null>(null)
const selected = ref<Set<string>>(new Set())

interface Transfer {
  id: number
  name: string
  direction: 'upload' | 'download'
  progress: TransferProgress | null
  status: 'running' | 'done' | 'failed'
  error: string | null
  controller: AbortController
}
const transfers = ref<Transfer[]>([])
let nextTransfer = 1

const newFolderOpen = ref(false)
const newFolderName = ref('')
const uploadOpen = ref(false)
const uploadFiles = ref<File[]>([])
const overwrite = ref(false)
const deleteOpen = ref(false)
const actionError = ref<string | null>(null)

const deps = computed<TransferDeps>(() => ({ client, apiBase: props.apiBase, getToken: props.getToken, createSocket: props.createSocket }))

const errorText = (key: FilesErrorKey) => t(`files.errors.${key}`)

// Recherche dans le dossier affiché (#125, arbitrage 8) : filtre les noms de la liste déjà reçue, sans
// requête à l'agent ; vidée à chaque changement de dossier.
const searchOpen = ref(false)
const search = ref('')
// Une sélection masquée par la recherche laisserait des actions inertes : on la vide.
watch(search, () => {
  selected.value = new Set()
})
const entries = computed<FileEntry[]>(() => {
  const all = listing.value?.entries ?? []
  const q = search.value.trim().toLocaleLowerCase()
  return q ? all.filter((e) => e.name.toLocaleLowerCase().includes(q)) : all
})
const atRoots = computed(() => !listing.value?.path)
const crumbs = computed(() => {
  const path = listing.value?.path
  const out: { label: string; path: string | null }[] = [{ label: t('files.roots'), path: null }]
  if (!path) return out
  if (windows.value) {
    const parts = path.replace(/\\$/, '').split('\\')
    parts.forEach((part, i) => out.push({ label: part, path: i === 0 ? `${part}\\` : parts.slice(0, i + 1).join('\\') }))
  } else {
    out.push({ label: '/', path: '/' })
    const parts = path === '/' ? [] : path.slice(1).split('/')
    parts.forEach((part, i) => out.push({ label: part, path: `/${parts.slice(0, i + 1).join('/')}` }))
  }
  return out
})
const footer = computed(() => {
  const total = entries.value.length
  const count = total === 1 ? t('files.footer.itemsOne', { n: total }) : t('files.footer.itemsMany', { n: total })
  const n = selected.value.size
  if (!n) return count
  return `${count} · ${n === 1 ? t('files.footer.selectedOne', { n }) : t('files.footer.selectedMany', { n })}`
})
const selectedEntries = computed(() => entries.value.filter((e) => selected.value.has(e.path)))
const canDownload = computed(() => selectedEntries.value.length > 0 && selectedEntries.value.every((e) => e.kind === 'file'))
const canDelete = computed(() => selectedEntries.value.length > 0 && selectedEntries.value.every((e) => e.kind === 'file' || e.kind === 'directory'))
const nameValid = computed(() => validName(newFolderName.value, windows.value))

function formatDate(value: string | null | undefined): string {
  if (!value) return '—'
  return new Date(value).toLocaleString(locale.value, { dateStyle: 'short', timeStyle: 'short' })
}

function failureText(result: Extract<Schemas['FilesResultDto'], { result: 'failed' }>): string {
  return errorText(agentErrorKey(result.code))
}

/** Liste un répertoire (`null` : les racines). Un chemin redirigé est suivi vers sa forme canonique. */
async function load(path: string | null, followed = false): Promise<void> {
  loading.value = true
  listError.value = null
  try {
    const { data, error, response } = await client.GET('/machines/{id}/files', { params: { path: { id: props.machine.id }, query: path ? { path } : {} } })
    if (!data) {
      listError.value = errorText(filesErrorKey(response?.status, errorCode(error)))
      return
    }
    if (data.result === 'listing') {
      if (data.path !== listing.value?.path) {
        search.value = ''
        copyNotice.value = null
      }
      listing.value = data
      selected.value = new Set()
    } else if (data.result === 'failed') {
      if (data.code === 'redirected' && data.canonical && !followed) return await load(data.canonical, true)
      listError.value = failureText(data)
    }
  } catch {
    listError.value = errorText('generic')
  } finally {
    loading.value = false
  }
}

function open(entry: FileEntry) {
  if (entry.kind === 'directory' || entry.kind === 'link') void load(entry.path)
  else toggle(entry)
}

function toggle(entry: FileEntry) {
  const next = new Set(selected.value)
  if (next.has(entry.path)) next.delete(entry.path)
  else next.add(entry.path)
  selected.value = next
}

function up() {
  if (atRoots.value) return
  void load(listing.value?.parent ?? null)
}

function refresh() {
  void load(listing.value?.path ?? null)
}

function startTransfer(name: string, direction: Transfer['direction'], run: (transfer: Transfer) => Promise<void>) {
  const transfer: Transfer = { id: nextTransfer++, name, direction, progress: null, status: 'running', error: null, controller: new AbortController() }
  transfers.value = [transfer, ...transfers.value]
  const live = transfers.value[0] as Transfer
  void run(live)
}

function percent(transfer: Transfer): number {
  const p = transfer.progress
  if (!p || p.size === 0) return transfer.status === 'done' ? 100 : 0
  return Math.min(100, Math.round((p.transferred / p.size) * 100))
}

function phaseText(transfer: Transfer): string {
  if (transfer.status === 'done') return t('files.transfers.done')
  if (transfer.status === 'failed') return transfer.error ?? errorText('generic')
  const p = transfer.progress
  if (!p) return t('files.transfers.starting')
  const resumed = p.attempt > 1 ? ` · ${t('files.transfers.resumed', { attempt: p.attempt })}` : ''
  return `${t(`files.transfers.phase.${p.phase}`)} · ${formatSize(p.transferred, units.value)} / ${formatSize(p.size, units.value)}${resumed}`
}

function upload() {
  const directory = listing.value?.path
  if (!directory) return
  const files = uploadFiles.value
  uploadOpen.value = false
  uploadFiles.value = []
  for (const file of files) {
    startTransfer(file.name, 'upload', async (transfer) => {
      const result = await uploadFile(deps.value, {
        machineId: props.machine.id,
        path: joinPath(directory, file.name, windows.value),
        file,
        overwrite: overwrite.value,
        signal: transfer.controller.signal,
        onProgress: (progress) => {
          transfer.progress = progress
        },
      })
      transfer.status = result.ok ? 'done' : 'failed'
      transfer.error = result.ok ? null : errorText(result.key)
      if (result.ok && listing.value?.path === directory) refresh()
    })
  }
}

function defaultSave(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = name
  link.click()
  setTimeout(() => URL.revokeObjectURL(url), 60_000)
}

function download() {
  for (const entry of selectedEntries.value.filter((e) => e.kind === 'file')) {
    startTransfer(entry.name, 'download', async (transfer) => {
      const result = await downloadFile(deps.value, {
        machineId: props.machine.id,
        path: entry.path,
        signal: transfer.controller.signal,
        onProgress: (progress) => {
          transfer.progress = progress
        },
      })
      transfer.status = result.ok ? 'done' : 'failed'
      transfer.error = result.ok ? null : errorText(result.key)
      if (result.ok) (props.saveFile ?? defaultSave)(result.blob, entry.name)
    })
  }
}

function cancel(transfer: Transfer) {
  transfer.controller.abort()
}

async function createFolder() {
  const directory = listing.value?.path
  if (!directory || !nameValid.value) return
  newFolderOpen.value = false
  actionError.value = null
  const path = joinPath(directory, newFolderName.value, windows.value)
  newFolderName.value = ''
  const { data, error, response } = await client.POST('/machines/{id}/files/directories', { params: { path: { id: props.machine.id } }, body: { path } })
  if (!data) actionError.value = errorText(filesErrorKey(response?.status, errorCode(error)))
  else if (data.result === 'failed') actionError.value = failureText(data)
  refresh()
}

async function remove() {
  deleteOpen.value = false
  actionError.value = null
  for (const entry of selectedEntries.value) {
    const { data, error, response } = await client.POST('/machines/{id}/files/delete', { params: { path: { id: props.machine.id } }, body: { path: entry.path } })
    if (!data) actionError.value = errorText(filesErrorKey(response?.status, errorCode(error)))
    else if (data.result === 'failed') actionError.value = failureText(data)
  }
  refresh()
}

function pickFiles(event: Event) {
  const input = event.target as HTMLInputElement
  uploadFiles.value = [...uploadFiles.value, ...Array.from(input.files ?? [])]
  input.value = ''
}

// Barre d'actions du bureau (#125, arbitrages de la designeuse) : Dossier parent, Rechercher, Envoyer des
// fichiers et Nouveau dossier visibles, avec leur libellé ; Télécharger et Supprimer (toujours confirmé)
// agissent sur la sélection ; Actualiser et Copier le chemin sont dans le même « ⋯ » qu'au téléphone.
const actions = computed(() => [
  { key: 'search', icon: 'search', enabled: true, run: toggleSearch },
  { key: 'upload', icon: 'upload', enabled: !atRoots.value, run: () => (uploadOpen.value = true) },
  { key: 'newFolder', icon: 'create-new-folder', enabled: !atRoots.value, run: () => (newFolderOpen.value = true) },
  { key: 'download', icon: 'download', enabled: canDownload.value, run: download },
  { key: 'delete', icon: 'delete', enabled: canDelete.value, run: () => (deleteOpen.value = true) },
])

// Au téléphone (#125, arbitrage 8) : trois icônes de 44 px (Dossier parent, Rechercher, Envoyer un
// fichier), le reste dans « ⋯ ». Avec une sélection, la barre devient Télécharger + « ⋯ » (Supprimer,
// jamais en icône seule, toujours confirmé).
const phoneMoreItems = computed<MoreMenuItem[]>(() => [
  { label: t('files.actions.newFolder'), icon: 'i-material-symbols-create-new-folder-outline-rounded', disabled: atRoots.value, test: 'files-more-newFolder', onSelect: () => (newFolderOpen.value = true) },
  { label: t('files.actions.refresh'), icon: 'i-material-symbols-refresh-rounded', test: 'files-more-refresh', onSelect: refresh },
  { label: t('files.actions.copyPath'), icon: 'i-material-symbols-content-copy-outline-rounded', disabled: atRoots.value, test: 'files-more-copyPath', onSelect: () => void copyPath() },
])
const desktopMoreItems = computed<MoreMenuItem[]>(() => [
  { label: t('files.actions.refresh'), icon: 'i-material-symbols-refresh-rounded', test: 'files-desktop-refresh', onSelect: refresh },
  { label: t('files.actions.copyPath'), icon: 'i-material-symbols-content-copy-outline-rounded', disabled: atRoots.value, test: 'files-desktop-copyPath', onSelect: () => void copyPath() },
])
const selectionMoreItems = computed<MoreMenuItem[]>(() => [
  { label: t('files.actions.delete'), icon: 'i-material-symbols-delete-outline-rounded', danger: true, disabled: !canDelete.value, test: 'files-more-delete', onSelect: () => (deleteOpen.value = true) },
])

function toggleSearch() {
  searchOpen.value = !searchOpen.value
  if (!searchOpen.value) search.value = ''
}

/** Message bref après « Copier le chemin » (réussite ou échec du presse-papiers). */
const copyNotice = ref<{ ok: boolean; text: string } | null>(null)
async function copyPath() {
  const path = listing.value?.path
  if (!path) return
  try {
    await navigator.clipboard.writeText(path)
    copyNotice.value = { ok: true, text: t('files.copied') }
  } catch {
    copyNotice.value = { ok: false, text: t('files.errors.copy') }
  }
}

/** Niveaux du chemin repliés au téléphone : seul le dossier courant reste, précédé de « … / » (#125, arbitrage 8). */
const PHONE_CRUMBS = 1
const crumbsCollapsed = computed(() => crumbs.value.length > PHONE_CRUMBS + 1)
const hiddenCrumb = computed(() => (crumbsCollapsed.value ? crumbs.value[crumbs.value.length - PHONE_CRUMBS - 1] : null))

function entryIcon(entry: FileEntry): string {
  if (entry.kind === 'directory') return 'folder'
  if (entry.kind === 'link') return 'link'
  return 'draft'
}

onMounted(() => {
  void load(null).then(() => {
    // Un seul point de départ (Unix : `/`) : on y entre directement.
    const only = listing.value && !listing.value.path && listing.value.entries.length === 1 ? listing.value.entries[0] : null
    if (only) void load(only.path)
  })
})

defineExpose({ load, upload, download, createFolder, remove, uploadFiles, overwrite, newFolderName, selected })
</script>

<template>
  <div class="flex flex-col gap-4">
    <div v-if="machine.status !== 'online'" role="status" class="flex gap-2.5 px-3.5 py-3 rounded-(--radius-sm) bg-(--warn-soft) text-ui" data-test="files-offline">
      <RmmIcon name="cloud-off" :size="18" class="text-(--warn)" />
      <span>{{ t('files.offline', { name: machine.hostname }) }}</span>
    </div>
    <p class="m-0 flex items-center gap-1.5 text-small text-(--text-2)" data-test="files-context">
      <RmmIcon name="shield" :size="16" />{{ t('files.system') }}
    </p>
    <div class="rmm-card overflow-hidden" data-test="file-browser">
      <div class="flex items-center gap-3 px-3.5 py-2.5 border-b border-(--border) flex-wrap">
        <button
          type="button"
          class="size-[34px] max-sm:size-11 grid place-items-center border border-(--border) rounded-(--radius-sm) bg-(--surface) cursor-pointer hover:bg-(--surface-2)"
          :class="atRoots ? 'opacity-40' : ''"
          :title="t('files.parent')"
          :aria-label="t('files.parent')"
          :disabled="atRoots"
          data-test="files-up"
          @click="up"
        >
          <RmmIcon name="arrow-upward" :size="18" />
        </button>
        <nav class="flex-1 min-w-[200px] max-sm:order-last max-sm:basis-full max-sm:min-w-0 flex items-center gap-0.5 h-[34px] max-sm:h-11 px-1.5 rounded-(--radius-sm) bg-(--surface-2) font-mono text-ui overflow-hidden" :aria-label="t('files.breadcrumb')" data-test="files-crumbs">
          <button
            v-if="hiddenCrumb"
            type="button"
            class="sm:hidden px-1.5 py-0.5 border-0 rounded bg-transparent font-mono text-ui text-(--text-2) cursor-pointer hover:bg-(--surface)"
            :title="t('files.pathCollapsed', { path: listing?.path ?? '' })"
            :aria-label="t('files.pathCollapsed', { path: listing?.path ?? '' })"
            data-test="files-crumbs-collapsed"
            @click="load(hiddenCrumb.path)"
          >
            …
          </button>
          <span v-if="hiddenCrumb" class="sm:hidden text-(--text-3)" aria-hidden="true">/</span>
          <span
            v-for="(crumb, i) in crumbs"
            :key="`${i}:${crumb.path}`"
            class="flex items-center gap-0.5 min-w-0"
            :class="crumbsCollapsed && i < crumbs.length - PHONE_CRUMBS ? 'max-sm:hidden' : ''"
            data-test="files-crumb"
          >
            <RmmIcon v-if="i > 0" name="chevron-right" :size="16" class="text-(--text-3) shrink-0" :class="crumbsCollapsed && i === crumbs.length - PHONE_CRUMBS ? 'max-sm:hidden' : ''" />
            <button
              type="button"
              class="px-1.5 py-0.5 border-0 rounded bg-transparent font-mono text-ui whitespace-nowrap cursor-pointer hover:bg-(--surface) max-sm:truncate max-sm:min-w-0"
              :class="i === crumbs.length - 1 ? 'text-(--text)' : 'text-(--text-2)'"
              @click="load(crumb.path)"
            >
              {{ crumb.label }}
            </button>
          </span>
        </nav>
        <div class="flex gap-1.5 flex-wrap max-sm:hidden" data-test="files-actions">
          <button
            v-for="action in actions"
            :key="action.key"
            type="button"
            class="inline-flex items-center gap-1.5 h-[34px] px-3 border border-(--border) rounded-(--radius-sm) bg-(--surface) text-ui font-medium cursor-pointer hover:bg-(--surface-2)"
            :class="[action.enabled ? '' : 'opacity-45 cursor-not-allowed', action.key === 'search' && searchOpen ? 'border-(--accent) bg-(--accent-soft) text-(--accent-strong)' : '']"
            :aria-pressed="action.key === 'search' ? searchOpen : undefined"
            :disabled="!action.enabled"
            :data-test="`files-${action.key}`"
            @click="action.run()"
          >
            <RmmIcon :name="action.icon" :size="18" />{{ t(`files.actions.${action.key}`) }}
          </button>
          <RmmMoreMenu :items="desktopMoreItems" test="files-desktop-more" trigger-class="size-[34px] grid place-items-center border border-(--border) rounded-(--radius-sm) bg-(--surface) text-(--text-2) cursor-pointer hover:bg-(--surface-2)" />
        </div>
        <div class="sm:hidden flex items-center gap-1.5" data-test="files-phone-actions">
          <template v-if="selected.size === 0">
            <button
              type="button"
              class="size-11 grid place-items-center border border-(--border) rounded-(--radius-sm) bg-(--surface) text-(--text-2) cursor-pointer hover:bg-(--surface-2)"
              :class="searchOpen ? 'border-(--accent) bg-(--accent-soft) text-(--accent-strong)' : ''"
              :aria-label="t('files.actions.search')"
              :title="t('files.actions.search')"
              :aria-pressed="searchOpen"
              :disabled="!listing"
              data-test="files-phone-search"
              @click="toggleSearch"
            >
              <RmmIcon name="search" :size="20" />
            </button>
            <button
              type="button"
              class="size-11 grid place-items-center border border-(--border) rounded-(--radius-sm) bg-(--surface) text-(--text-2) cursor-pointer hover:bg-(--surface-2)"
              :class="atRoots ? 'opacity-45 cursor-not-allowed' : ''"
              :aria-label="t('files.actions.upload')"
              :title="t('files.actions.upload')"
              :disabled="atRoots"
              data-test="files-phone-upload"
              @click="uploadOpen = true"
            >
              <RmmIcon name="upload" :size="20" />
            </button>
            <RmmMoreMenu :items="phoneMoreItems" test="files-more" trigger-class="size-11 grid place-items-center border border-(--border) rounded-(--radius-sm) bg-(--surface) text-(--text-2) cursor-pointer hover:bg-(--surface-2)" />
          </template>
          <template v-else>
            <button
              type="button"
              class="inline-flex items-center gap-1.5 h-11 px-3 border border-(--border) rounded-(--radius-sm) bg-(--surface) text-ui font-medium cursor-pointer hover:bg-(--surface-2)"
              :class="canDownload ? '' : 'opacity-45 cursor-not-allowed'"
              :disabled="!canDownload"
              data-test="files-phone-download"
              @click="download"
            >
              <RmmIcon name="download" :size="18" />{{ t('files.actions.download') }}
            </button>
            <RmmMoreMenu :items="selectionMoreItems" test="files-selection-more" trigger-class="size-11 grid place-items-center border border-(--border) rounded-(--radius-sm) bg-(--surface) text-(--text-2) cursor-pointer hover:bg-(--surface-2)" />
          </template>
        </div>
      </div>
      <div v-if="searchOpen" class="px-3.5 py-2.5 border-b border-(--border)">
        <label class="flex items-center gap-2 h-[38px] max-sm:h-11 px-3 rounded-(--radius-sm) bg-(--surface) border border-(--border) text-(--text-3)">
          <RmmIcon name="search" :size="18" />
          <input v-model="search" type="search" class="flex-1 min-w-0 border-none bg-transparent outline-none text-(--text) text-ui" :placeholder="t('files.search.placeholder')" :aria-label="t('files.search.placeholder')" data-test="files-search-input">
        </label>
      </div>
      <p v-if="copyNotice" :role="copyNotice.ok ? 'status' : 'alert'" class="m-0 px-3.5 py-2 border-b border-(--border) text-small" :class="copyNotice.ok ? 'text-(--text-2)' : 'text-(--err)'" data-test="files-copy-notice">{{ copyNotice.text }}</p>

      <div class="grid grid-cols-[28px_minmax(0,1fr)_110px_160px] gap-4 max-sm:grid-cols-[28px_minmax(0,1fr)_auto] max-sm:gap-x-3 max-sm:gap-y-0.5 px-5 py-2.5 border-b border-(--border) text-small font-medium text-(--text-2)">
        <span />
        <span>{{ t('files.columns.name') }}</span>
        <span class="text-right">{{ t('files.columns.size') }}</span>
        <span class="max-sm:col-start-2">{{ t('files.columns.modified') }}</span>
      </div>

      <div v-if="loading && !listing" class="px-5 py-14 text-center text-(--text-3)">{{ t('common.loading') }}</div>
      <div v-else-if="listError" role="alert" class="px-5 py-10 text-center text-(--err)" data-test="files-error">{{ listError }}</div>
      <template v-else>
        <div
          v-for="entry in entries"
          :key="entry.path"
          class="grid grid-cols-[28px_minmax(0,1fr)_110px_160px] gap-4 max-sm:grid-cols-[28px_minmax(0,1fr)_auto] max-sm:gap-x-3 max-sm:gap-y-0.5 items-center px-5 py-[11px] border-b border-(--border) cursor-pointer hover:bg-(--surface-2)"
          :class="selected.has(entry.path) ? 'bg-(--accent-soft)' : ''"
          data-test="files-row"
          @click="open(entry)"
        >
          <RmmCheckbox :checked="selected.has(entry.path)" :label="t('files.select', { name: entry.name })" @toggle="toggle(entry)" />
          <span class="flex items-center gap-3 min-w-0">
            <RmmIcon :name="entryIcon(entry)" :filled="entry.kind === 'directory'" :size="21" :class="entry.kind === 'directory' ? 'text-(--accent-strong)' : 'text-(--text-3)'" />
            <span class="whitespace-nowrap overflow-hidden text-ellipsis">{{ entry.name }}</span>
          </span>
          <span class="text-right font-mono text-small text-(--text-2)">{{ entry.kind === 'file' ? formatSize(entry.size, units) : '—' }}</span>
          <span class="text-ui text-(--text-2) max-sm:col-start-2 max-sm:text-small" data-test="files-modified">{{ formatDate(entry.modified) }}</span>
        </div>
        <div v-if="entries.length === 0" class="px-5 py-14 text-center text-(--text-2)" data-test="files-empty">{{ t('files.empty') }}</div>
      </template>
      <div class="px-5 py-2.5 text-small text-(--text-2)" data-test="files-footer">
        {{ footer }}<template v-if="listing?.truncated"> · {{ t('files.truncated') }}</template>
      </div>
    </div>

    <p v-if="actionError" role="alert" class="m-0 text-ui text-(--err)" data-test="files-action-error">{{ actionError }}</p>

    <div v-if="transfers.length" class="rmm-card divide-y divide-(--border)" data-test="files-transfers">
      <div v-for="transfer in transfers" :key="transfer.id" class="flex items-center gap-3 px-5 py-3">
        <RmmIcon :name="transfer.direction === 'upload' ? 'upload' : 'download'" :size="20" class="text-(--text-2)" />
        <div class="flex-1 min-w-0 flex flex-col gap-1">
          <span class="text-body whitespace-nowrap overflow-hidden text-ellipsis">{{ transfer.name }}</span>
          <div class="h-1.5 rounded-full bg-(--surface-2) overflow-hidden">
            <div class="h-full" :class="transfer.status === 'failed' ? 'bg-(--err)' : 'bg-(--accent)'" :style="{ width: `${percent(transfer)}%` }" />
          </div>
          <span class="text-small" :class="transfer.status === 'failed' ? 'text-(--err)' : 'text-(--text-2)'" data-test="files-transfer-status">{{ phaseText(transfer) }}</span>
        </div>
        <button
          v-if="transfer.status === 'running'"
          type="button"
          class="h-8 px-3 border border-(--border) rounded-(--radius-sm) bg-(--surface) text-ui cursor-pointer hover:bg-(--surface-2)"
          @click="cancel(transfer)"
        >
          {{ t('files.transfers.cancel') }}
        </button>
      </div>
    </div>

    <RmmModal
      v-model:open="newFolderOpen"
      icon="create-new-folder"
      width="460px"
      :title="t('files.newFolder.title')"
      :description="listing?.path ?? ''"
      :primary-label="t('files.newFolder.create')"
      :primary-disabled="!nameValid"
      @primary="createFolder"
    >
      <label class="flex flex-col gap-1.5">
        <span class="rmm-label">{{ t('files.newFolder.name') }}</span>
        <input v-model="newFolderName" class="rmm-input" :placeholder="t('files.newFolder.placeholder')" data-test="files-folder-name" />
      </label>
    </RmmModal>

    <RmmModal
      v-model:open="uploadOpen"
      icon="upload"
      width="500px"
      :title="t('files.upload.title')"
      :description="t('files.upload.description', { path: listing?.path ?? '' })"
      :primary-label="uploadFiles.length > 1 ? t('files.upload.submitMany', { n: uploadFiles.length }) : t('files.upload.submit')"
      :primary-disabled="uploadFiles.length === 0"
      @primary="upload"
    >
      <div class="flex flex-col gap-3">
        <label class="flex flex-col items-center gap-1.5 px-4 py-6 border border-dashed border-(--border) rounded-(--radius-sm) text-(--text-2) cursor-pointer">
          <RmmIcon name="upload-file" :size="34" />
          <span class="text-body text-(--text) font-medium">{{ t('files.upload.choose') }}</span>
          <input type="file" multiple class="hidden" data-test="files-input" @change="pickFiles" />
        </label>
        <ul v-if="uploadFiles.length" class="m-0 p-0 list-none flex flex-col gap-1 text-ui">
          <li v-for="file in uploadFiles" :key="file.name" class="flex justify-between gap-3">
            <span class="overflow-hidden text-ellipsis whitespace-nowrap">{{ file.name }}</span>
            <span class="font-mono text-(--text-2)">{{ formatSize(file.size, units) }}</span>
          </li>
        </ul>
        <label class="flex items-center gap-2 text-ui">
          <input v-model="overwrite" type="checkbox" data-test="files-overwrite" />
          {{ t('files.upload.overwrite') }}
        </label>
      </div>
    </RmmModal>

    <RmmModal
      v-model:open="deleteOpen"
      icon="delete"
      danger
      width="480px"
      :title="selectedEntries.length > 1 ? t('files.delete.titleMany', { n: selectedEntries.length }) : t('files.delete.title')"
      :description="t('files.delete.description')"
      :primary-label="t('files.actions.delete')"
      @primary="remove"
    />
  </div>
</template>
