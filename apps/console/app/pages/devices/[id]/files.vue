<script setup lang="ts">
// Onglet « Fichiers » du détail d'un appareil (lot 6) : `FileBrowser` sur la machine du détail. Sans la
// capacité « transférer des fichiers », l'onglet est masqué et cette page le dit (le serveur refuse de
// toute façon).
import { getRmmApiToken } from '~/composables/useRmmApi'
import { useDeviceContext } from '~/composables/useDeviceContext'
import { apiBaseUrl } from '~/utils/rmm-client'

const { machine } = useDeviceContext()
const { can, status } = useRmmMe()

const apiBase = apiBaseUrl(String(useRuntimeConfig().public.rmmApiBase ?? ''), window.location.origin)
</script>

<template>
  <div v-if="status === 'pending' || status === 'idle'" class="rmm-card px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
  <div v-else-if="!can('transfer_files')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="files-forbidden">{{ $t('files.forbidden') }}</div>
  <FileBrowser v-else-if="machine" :key="machine.id" :machine="machine" :api-base="apiBase" :get-token="getRmmApiToken" />
</template>
