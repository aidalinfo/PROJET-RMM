<script setup lang="ts">
// Pastille de niveau d'un événement Windows (couleurs d'état de la maquette).
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import type { EventLevel } from '~/utils/event-log-query'

const props = defineProps<{ level: EventLevel }>()
const { t } = useI18n()
const cls = computed(() => {
  switch (props.level) {
    case 'critical':
    case 'error':
      return 'bg-(--err-soft) text-(--err)'
    case 'warning':
      return 'bg-(--warn-soft) text-(--warn)'
    case 'information':
      return 'bg-(--accent-soft) text-(--accent-strong)'
    default:
      return 'bg-(--surface-2) text-(--text-2)'
  }
})
</script>

<template>
  <span class="rmm-pill" :class="cls" :data-level="level"><span class="size-1.5 rounded-full bg-current" />{{ t(`events.levels.${level}`) }}</span>
</template>
