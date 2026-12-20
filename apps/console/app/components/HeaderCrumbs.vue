<script lang="ts">
/** Maillon déjà traduit du fil d'Ariane ; `to` en fait un lien (sauf le dernier, la page courante). */
export interface HeaderCrumb {
  label: string
  to?: string
}
</script>

<script setup lang="ts">
// Fil d'Ariane de l'en-tête (maquette §2, #202) : « Cabinet Morel › Appareils › PC-COMPTA-02 », séparateur
// `chevron_right`, dernier maillon en graisse 600. Au téléphone, seul le dernier maillon reste, précédé d'un
// retour vers le maillon cliquable le plus proche (il remplace le lien « Retour » des pages).
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'

const props = defineProps<{ items: HeaderCrumb[] }>()
const { t } = useI18n()

const back = computed(() => [...props.items.slice(0, -1)].reverse().find((c) => c.to) ?? null)
</script>

<template>
  <nav class="flex items-center gap-1.5 flex-1 min-w-0" :aria-label="t('header.breadcrumb')" data-test="crumbs">
    <NuxtLink
      v-if="back?.to"
      :to="back.to"
      class="min-[640px]:hidden size-11 -ml-2 flex-none grid place-items-center rounded-(--radius-sm) text-(--text-2) no-underline hover:no-underline hover:bg-(--surface-2) hover:text-(--text)"
      :aria-label="t('header.backTo', { label: back.label })"
      :title="t('header.backTo', { label: back.label })"
      data-test="crumb-back"
    >
      <RmmIcon name="arrow-back" :size="20" />
    </NuxtLink>
    <span v-for="(c, i) in items" :key="i" class="flex items-center gap-1.5 min-w-0" :class="i < items.length - 1 ? 'max-[639px]:hidden' : ''" data-test="crumb">
      <RmmIcon v-if="i > 0" name="chevron-right" :size="16" class="shrink-0 text-(--text-3) max-[639px]:hidden" />
      <span v-if="i === items.length - 1" class="truncate text-(--text) font-semibold" aria-current="page">{{ c.label }}</span>
      <NuxtLink v-else-if="c.to" :to="c.to" class="truncate text-(--text-2) no-underline hover:underline hover:text-(--text)">{{ c.label }}</NuxtLink>
      <span v-else class="truncate text-(--text-2)">{{ c.label }}</span>
    </span>
  </nav>
</template>
