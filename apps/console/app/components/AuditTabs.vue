<script setup lang="ts">
// Onglets de la rubrique « Événements » : journal d'audit et enregistrements des sessions terminal
// (ADR 0024), sur le modèle d'ExecutionsTabs.
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import { vScrollFade } from '~/utils/scroll-fade'

defineProps<{ active: 'journal' | 'terminalSessions' }>()
const { t } = useI18n()
const tabs = [
  { key: 'journal', to: '/audit', icon: 'history' },
  { key: 'terminalSessions', to: '/terminal-recordings', icon: 'terminal' },
] as const
</script>

<template>
  <nav v-scroll-fade class="flex gap-1 border-b border-(--border) overflow-x-auto" :aria-label="t('audit.tabs.label')">
    <NuxtLink
      v-for="tab in tabs"
      :key="tab.key"
      :to="tab.to"
      class="flex items-center gap-2 h-11 px-3.5 -mb-px border-b-2 no-underline hover:no-underline whitespace-nowrap"
      :class="active === tab.key ? 'border-(--accent) text-(--text) font-semibold' : 'border-transparent text-(--text-2) font-normal hover:text-(--text)'"
      :data-test="`audit-tab-${tab.key}`"
    >
      <RmmIcon :name="tab.icon" :size="18" />{{ t(`audit.tabs.${tab.key}`) }}
    </NuxtLink>
  </nav>
</template>
