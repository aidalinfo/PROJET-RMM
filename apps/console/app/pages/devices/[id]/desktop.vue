<script setup lang="ts">
// Onglet « Bureau » du détail d'un appareil (lot 4) : `DesktopView` sur la machine du détail. Sans la
// capacité « prise en main », l'onglet est masqué et cette page le dit (le serveur refuse de toute
// façon) ; hors Windows, le bureau distant n'existe pas encore (lots 9 et 10).
import { getRmmApiToken } from '~/composables/useRmmApi'
import { useDeviceContext } from '~/composables/useDeviceContext'
import { apiBaseUrl } from '~/utils/rmm-client'

const { machine } = useDeviceContext()
const { can, status } = useRmmMe()

const apiBase = apiBaseUrl(String(useRuntimeConfig().public.rmmApiBase ?? ''), window.location.origin)
</script>

<template>
  <div v-if="status === 'pending' || status === 'idle'" class="rmm-card px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
  <div v-else-if="!can('remote_control')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="desktop-forbidden">{{ $t('desktop.forbidden') }}</div>
  <div v-else-if="machine && machine.os_family !== 'windows'" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="desktop-not-windows">{{ $t('desktop.windowsOnly') }}</div>
  <DesktopView v-else-if="machine" :key="machine.id" :machine="machine" :api-base="apiBase" :get-token="getRmmApiToken" />
</template>
