<script setup lang="ts">
// Liens de pied de page vers les pages juridiques du service hébergé (issues #142 à #146) : pied de
// l'écran de connexion et pied de la barre latérale. Rien n'est rendu sans URL de base configurée
// (`NUXT_PUBLIC_LEGAL_BASE_URL`, app/utils/legal.ts). Les pages s'ouvrent dans un nouvel onglet : la
// personne ne perd pas son formulaire ni sa session de prise en main.
// Relecture design (#153) : liens séparés par « · », zone cliquable de 24 px au moins ; dans la barre latérale
// (204 px utiles), libellé court « Mentions » et gris plus clair que `--side-text-2`. Les libellés anglais n'y
// tiennent pas sur une ligne : la liste passe à la suivante, entre deux liens, le séparateur en fin de ligne.
import { computed } from 'vue'

import { legalLinks, type LegalPublicConfig } from '~/utils/legal'

const props = withDefaults(defineProps<{ tone?: 'page' | 'side' }>(), { tone: 'page' })

const links = computed(() => legalLinks(useRuntimeConfig().public.legal as LegalPublicConfig | undefined))
const side = computed(() => props.tone === 'side')
const labelKey = (page: string) => (side.value && page === 'notice' ? 'legal.noticeShort' : `legal.${page}`)
</script>

<template>
  <nav v-if="links.length" :aria-label="$t('legal.label')" data-test="legal-links">
    <ul
      class="m-0 p-0 list-none flex flex-wrap items-center"
      :class="side ? 'text-caption' : 'text-small'"
    >
      <li v-for="(link, i) in links" :key="link.page" class="flex items-center whitespace-nowrap">
        <a
          :href="link.href"
          target="_blank"
          rel="noopener"
          class="inline-flex items-center min-h-6 underline-offset-2 hover:underline"
          :class="side ? 'text-(--side-text)/85 hover:text-(--side-text)' : 'text-(--text-2) hover:text-(--text)'"
          :data-test="`legal-link-${link.page}`"
        >{{ $t(labelKey(link.page)) }}</a>
        <span v-if="i < links.length - 1" aria-hidden="true" class="px-1.5" :class="side ? 'text-(--side-text-2)' : 'text-(--text-3)'">·</span>
      </li>
    </ul>
  </nav>
</template>
