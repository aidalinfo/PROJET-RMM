<script setup lang="ts">
// Onglets de la rubrique « Scripts » : historique des exécutions et bibliothèque (onglets du détail
// d'appareil de la maquette).
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import { vScrollFade } from '~/utils/scroll-fade'

defineProps<{ active: 'history' | 'library' | 'scheduled' }>()
const { t } = useI18n()
const tabs = [
  { key: 'history', to: '/executions', icon: 'history' },
  { key: 'library', to: '/scripts', icon: 'library-books' },
  { key: 'scheduled', to: '/scheduled-tasks', icon: 'event-repeat' },
] as const
</script>

<template>
  <nav v-scroll-fade class="flex gap-1 border-b border-(--border) overflow-x-auto" :aria-label="t('executions.tabs.label')">
    <NuxtLink
      v-for="tab in tabs"
      :key="tab.key"
      :to="tab.to"
      class="flex items-center gap-2 h-11 px-3.5 -mb-px border-b-2 no-underline hover:no-underline whitespace-nowrap"
      :class="active === tab.key ? 'border-(--accent) text-(--text) font-semibold' : 'border-transparent text-(--text-2) font-normal hover:text-(--text)'"
    >
      <RmmIcon :name="tab.icon" :size="18" />{{ t(`executions.tabs.${tab.key}`) }}
    </NuxtLink>
  </nav>
</template>
