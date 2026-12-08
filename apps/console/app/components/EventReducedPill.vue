<script setup lang="ts">
// Marqueur d'un événement que l'agent n'a pas su analyser, renvoyé en version réduite (#104). Il
// prend la place de la pastille de niveau : l'agent n'a pas pu lire le niveau.
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'

const { t } = useI18n()
</script>

<template>
  <span class="rmm-pill bg-(--surface-2) text-(--text-2)" :title="t('events.reduced.hint')" data-test="event-reduced"><RmmIcon name="help" :size="14" />{{ t('events.reduced.badge') }}</span>
</template>
