<script setup lang="ts">
// Onglets de la rubrique « Paquets » (lot 5) : dépôt de paquets, déploiements, fenêtres de maintenance ;
// et mises à jour de l'agent (mécanisme 7).
import { vScrollFade } from '~/utils/scroll-fade'

defineProps<{ active: 'packages' | 'deployments' | 'windows' | 'agentUpdates' }>()
const tabs = [
  { key: 'packages', to: '/packages', icon: 'deployed-code' },
  { key: 'deployments', to: '/deployments', icon: 'play-arrow' },
  { key: 'windows', to: '/maintenance-windows', icon: 'schedule' },
  { key: 'agentUpdates', to: '/agent-updates', icon: 'update' },
] as const
</script>

<template>
  <nav v-scroll-fade class="flex gap-1 border-b border-(--border) overflow-x-auto" :aria-label="$t('packages.tabs.label')">
    <NuxtLink
      v-for="tab in tabs"
      :key="tab.key"
      :to="tab.to"
      class="flex items-center gap-2 h-11 px-3.5 -mb-px border-b-2 no-underline hover:no-underline whitespace-nowrap"
      :class="active === tab.key ? 'border-(--accent) text-(--text) font-semibold' : 'border-transparent text-(--text-2) font-normal hover:text-(--text)'"
      :data-test="`packages-tab-${tab.key}`"
    >
      <RmmIcon :name="tab.icon" :size="18" />{{ $t(`packages.tabs.${tab.key}`) }}
    </NuxtLink>
  </nav>
</template>
