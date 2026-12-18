<script lang="ts">
export interface SidebarNavEntry {
  key: string
  icon: string
  to?: string
  active: boolean
  /**
   * Pastille de compteur (ex. demandes des agents IA en attente) : affichée si `count` > 0. `tone: 'warn'`
   * la passe en couleur « attention », `icon` la précède d'une icône (demandes d'aide, #202).
   */
  badge?: { count: number; label: string; tone?: 'warn'; icon?: string }
  /** Sous-entrées, affichées seulement quand l'entrée est active. */
  children?: { key: string; to: string; active: boolean }[]
}
</script>

<script setup lang="ts">
// Navigation principale de la barre latérale (maquette §2). Une entrée avec une destination est un lien
// (suivi de ses sous-entrées quand sa rubrique est ouverte) ; une entrée sans destination (lot non livré)
// est affichée seule, désactivée, avec la mention « Bientôt ». L'état actif est calculé par la coque
// (`layouts/default.vue`) : ce composant ne lit pas la route, ce qui le rend testable hors de Nuxt.
import { useI18n } from 'vue-i18n'

import RmmIcon from '~/components/RmmIcon.vue'

defineProps<{ items: SidebarNavEntry[] }>()

const { t } = useI18n()
</script>

<template>
  <nav class="flex flex-col gap-0.5" :aria-label="t('nav.label')">
    <template v-for="item in items" :key="item.key">
      <template v-if="item.to">
        <NuxtLink
          :to="item.to"
          class="flex items-center gap-2 h-11 min-[960px]:h-10 px-2.5 rounded-(--radius-sm) no-underline hover:no-underline hover:text-(--side-text)"
          :class="item.active ? 'bg-(--side-active) text-(--side-active-text) font-semibold shadow-[inset_3px_0_0_var(--side-mark)]' : 'text-(--side-text-2) font-medium'"
          :aria-current="item.active ? 'page' : undefined"
          :data-test="`nav-${item.key}`"
        >
          <RmmIcon :name="item.icon" class="shrink-0" />
          <!-- Toujours sur une ligne (recette du 9/12, écart M) : « Actions des agents IA » tient en gras avec son
               compteur dans les 240 px de la barre ; au-delà, le libellé s'abrège, en entier au survol. -->
          <span class="flex-1 min-w-0 truncate whitespace-nowrap tracking-[-0.02em]" :title="t(`nav.${item.key}`)" data-test="nav-label">{{ t(`nav.${item.key}`) }}</span>
          <span
            v-if="item.badge && item.badge.count > 0"
            class="shrink-0 min-w-5 h-5 px-1.5 flex items-center justify-center gap-0.5 rounded-full text-caption font-semibold"
            :class="item.badge.tone === 'warn' ? 'bg-(--warn-soft) text-(--warn)' : 'bg-(--side-mark) text-(--side-bg)'"
            :title="item.badge.label"
            :aria-label="item.badge.label"
            :data-tone="item.badge.tone"
            :data-test="`nav-${item.key}-badge`"
          ><RmmIcon v-if="item.badge.icon" :name="item.badge.icon" :size="14" class="-ml-0.5" />{{ item.badge.count }}</span>
        </NuxtLink>
        <template v-if="item.children && item.active">
          <NuxtLink
            v-for="child in item.children"
            :key="child.key"
            :to="child.to"
            class="flex items-center h-11 min-[960px]:h-8 pl-[38px] pr-2.5 rounded-(--radius-sm) text-ui no-underline hover:no-underline hover:text-(--side-text)"
            :class="child.active ? 'text-(--side-active-text) font-semibold' : 'text-(--side-text-2) font-medium'"
            :data-test="`nav-${child.key}`"
          >
            <span class="min-w-0 truncate whitespace-nowrap" :title="t(`nav.${child.key}`)">{{ t(`nav.${child.key}`) }}</span>
          </NuxtLink>
        </template>
      </template>
      <span
        v-else
        class="flex items-center gap-2 h-10 px-2.5 rounded-(--radius-sm) text-(--side-text-2) font-medium opacity-45 cursor-not-allowed"
        :title="t('nav.comingSoon')"
        aria-disabled="true"
        :data-test="`nav-${item.key}`"
      >
        <RmmIcon :name="item.icon" class="shrink-0" />
        <span class="flex-1 min-w-0 truncate whitespace-nowrap" :title="t(`nav.${item.key}`)">{{ t(`nav.${item.key}`) }}</span>
        <span class="text-caption uppercase tracking-[0.06em]" data-test="nav-soon">{{ t('nav.soon') }}</span>
      </span>
    </template>
  </nav>
</template>
