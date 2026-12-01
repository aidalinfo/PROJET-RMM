<script setup lang="ts">
// Onglet « Bureau » du détail d'un appareil (lot 4) : `DesktopView` sur la machine du détail. Sans la
// capacité « prise en main », l'onglet est masqué et cette page le dit (le serveur refuse de toute
// façon) ; le bureau distant existe pour Windows, Linux (X11), macOS (lot 10, phase 2) et Android (lot 13). Un
// agent qui n'annonce pas le bureau distant (`capabilities` sans `desktop`) est signalé sans ouvrir.
import { getRmmApiToken } from '~/composables/useRmmApi'
import { useDeviceContext } from '~/composables/useDeviceContext'
import { apiBaseUrl } from '~/utils/rmm-client'
import { agentLacksDesktop, DESKTOP_OS_FAMILIES } from '~/utils/desktop-session'

const { machine } = useDeviceContext()
const { can, status } = useRmmMe()

const apiBase = apiBaseUrl(String(useRuntimeConfig().public.rmmApiBase ?? ''), window.location.origin)
</script>

<template>
  <div v-if="status === 'pending' || status === 'idle'" class="rmm-card px-5 py-10 text-center text-(--text-3)">{{ $t('common.loading') }}</div>
  <div v-else-if="!can('remote_control')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="desktop-forbidden">{{ $t('desktop.forbidden') }}</div>
  <div v-else-if="machine && !DESKTOP_OS_FAMILIES.includes(machine.os_family ?? '')" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="desktop-unsupported-os">{{ $t('desktop.unsupportedOs') }}</div>
  <div v-else-if="agentLacksDesktop(machine)" class="rmm-card px-5 py-16 text-center text-(--text-2)" data-test="desktop-agent-lacks">{{ $t('desktop.agentLacksDesktop') }}</div>
  <DesktopView v-else-if="machine" :key="machine.id" :machine="machine" :api-base="apiBase" :get-token="getRmmApiToken" />
</template>
