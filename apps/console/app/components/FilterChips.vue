<script setup lang="ts">
// Filtres posés d'une liste, en étiquettes retirables d'un clic (#125, arbitrage 6). Au téléphone, seul
// le filtre principal reste visible : les autres sont dans « Filtres », et ces étiquettes disent ce qui
// filtre la liste sans ouvrir le panneau. Rien quand aucun filtre secondaire n'est posé.
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'
import type { FilterChip } from '~/utils/filter-chips'

defineProps<{ chips: FilterChip[] }>()
const emit = defineEmits<{ remove: [key: string] }>()
const { t } = useI18n()
</script>

<template>
  <ul v-if="chips.length" class="m-0 p-0 list-none flex gap-1.5 flex-wrap" :aria-label="t('common.activeFilters')" data-test="filter-chips">
    <li v-for="chip in chips" :key="chip.key">
      <button
        type="button"
        class="inline-flex items-center gap-1 h-11 min-[960px]:h-8 pl-3 pr-2 rounded-full border border-(--accent) bg-(--accent-soft) text-(--accent-strong) text-ui font-medium cursor-pointer max-w-[280px]"
        :aria-label="t('common.removeFilter', { filter: chip.label })"
        :data-chip="chip.key"
        @click="emit('remove', chip.key)"
      >
        <span class="truncate">{{ chip.label }}</span><RmmIcon name="close" :size="16" />
      </button>
    </li>
  </ul>
</template>
