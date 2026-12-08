<script setup lang="ts">
// Dépôt du fichier d'une version MSI, EXE, `.deb` ou `.rpm` : envoi en flux brut avec barre de progression, puis taille
// et empreinte SHA-256 **calculées par le serveur** (l'agent les vérifie avant d'exécuter, CDC §4.3
// mécanisme 8). Refus traduits : 413 (trop volumineux), 409 (quota ou fichier déjà déposé).
import type { Schemas } from '@rmm/api-client'

import { formatBytes, formatPercent } from '~/utils/parc-format'
import { fileExtension, type PackageKind, uploadErrorKey } from '~/utils/packages'

const props = defineProps<{ versionId: string; kind: PackageKind }>()
const emit = defineEmits<{ uploaded: [version: Schemas['PackageVersionDto']] }>()

const { t, locale } = useI18n()
const uploader = usePackageUploader()

const file = ref<File | null>(null)
const loaded = ref(0)
const total = ref(0)
const state = ref<'idle' | 'uploading' | 'done' | 'error'>('idle')
const errorText = ref<string | null>(null)
const result = ref<Schemas['PackageVersionDto'] | null>(null)

const accept = computed(() => fileExtension(props.kind))
const ratio = computed(() => (total.value > 0 ? Math.min(1, loaded.value / total.value) : 0))

function pick(event: Event) {
  const input = event.target as HTMLInputElement
  file.value = input.files?.[0] ?? null
  state.value = 'idle'
  errorText.value = null
}

async function send() {
  const f = file.value
  if (!f || state.value === 'uploading') return
  if (!uploader) {
    state.value = 'error'
    errorText.value = t('packages.upload.errors.network')
    return
  }
  state.value = 'uploading'
  errorText.value = null
  loaded.value = 0
  total.value = f.size
  try {
    const res = await uploader(props.versionId, f, (p) => {
      loaded.value = p.loaded
      total.value = p.total
    })
    if (res.ok) {
      result.value = res.version
      state.value = 'done'
      emit('uploaded', res.version)
    } else {
      state.value = 'error'
      errorText.value = t(uploadErrorKey(res.status, res.code))
    }
  } catch {
    state.value = 'error'
    errorText.value = t('packages.upload.errors.network')
  }
}
</script>

<template>
  <div class="flex flex-col gap-3" data-test="file-upload">
    <template v-if="state !== 'done'">
      <div class="flex items-center gap-3 flex-wrap">
        <label class="rmm-btn cursor-pointer">
          <RmmIcon name="folder" :size="18" />{{ file ? $t('packages.upload.change') : $t('packages.upload.choose', { ext: accept }) }}
          <input type="file" class="sr-only" :accept="accept" :disabled="state === 'uploading'" data-test="file-input" @change="pick">
        </label>
        <span v-if="file" class="text-ui flex items-center gap-2 min-w-0">
          <span class="font-mono truncate" data-test="file-name">{{ file.name }}</span>
          <span class="text-(--text-2)">{{ formatBytes(file.size, locale) }}</span>
        </span>
        <button type="button" class="rmm-btn rmm-btn--primary ml-auto" :disabled="!file || state === 'uploading'" data-test="upload" @click="send">
          <RmmIcon name="upload" :size="18" />{{ $t('packages.upload.send') }}
        </button>
      </div>
      <div v-if="state === 'uploading'" class="flex flex-col gap-1.5" role="status" data-test="upload-progress">
        <div class="h-2 rounded-full bg-(--surface-2) overflow-hidden" role="progressbar" :aria-valuenow="Math.round(ratio * 100)" aria-valuemin="0" aria-valuemax="100" :aria-label="$t('packages.upload.progressLabel')">
          <div class="h-full bg-(--accent) transition-[width]" :style="{ width: `${ratio * 100}%` }" />
        </div>
        <span class="text-small text-(--text-2)" data-test="upload-percent">{{ $t('packages.upload.progress', { percent: formatPercent(ratio, locale), sent: formatBytes(loaded, locale), total: formatBytes(total, locale) }) }}</span>
        <span v-if="ratio >= 1" class="text-small text-(--text-2)">{{ $t('packages.upload.hashing') }}</span>
      </div>
      <p class="m-0 text-small text-(--text-3)">{{ $t('packages.upload.help') }}</p>
      <FormError :message="errorText" />
    </template>
    <div v-else-if="result" class="flex flex-col gap-2 px-3.5 py-3 rounded-(--radius-sm) bg-(--ok-soft) text-ui" role="status" data-test="upload-done">
      <span class="flex items-center gap-2 font-semibold"><RmmIcon name="check-circle" :size="18" class="text-(--ok)" />{{ $t('packages.upload.done') }}</span>
      <span>{{ $t('packages.upload.size') }} <span class="font-mono" data-test="upload-size">{{ formatBytes(result.size_bytes ?? 0, locale) }}</span></span>
      <span class="flex flex-col gap-0.5">{{ $t('packages.upload.sha256') }}<span class="font-mono text-small break-all" data-test="upload-sha">{{ result.sha256 }}</span></span>
    </div>
  </div>
</template>
