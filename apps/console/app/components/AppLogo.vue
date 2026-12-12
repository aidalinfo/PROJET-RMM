<script setup lang="ts">
// Logo PALMI (spec #166, § 3) : les SVG du kit copiés tels quels dans `public/brand/` (brand/palmi-v0.2/logos/svg/),
// jamais redessinés. `inverted` (barre latérale et tiroir, sur l'aubergine) : logo inversé, lavande et viseur
// clair, dans les deux thèmes. Sinon (connexion, page publique `/d/…`, erreur) : logo couleur sur fond clair,
// logo inversé en thème sombre. Texte alternatif : `app.name` (« PALMI »).
//
// Hauteur affichée : 32 px (28 px au moins, brandbook « Protection et tailles »). Zone de protection : un bras
// de coin, 5 u, soit 41,25 / 144,25 de la hauteur du logo (9,2 px à 32 px), portée par la marge de 10 px du
// conteneur : aucun texte ni bord n'y entre.
defineProps<{ inverted?: boolean }>()

/** Dimensions affichées (rapport du viewBox du kit : 284,75 × 144,25). */
const HEIGHT = 32
const WIDTH = Math.round((HEIGHT * 284.75) / 144.25)
</script>

<template>
  <div class="flex p-2.5" data-test="app-logo">
    <img
      v-if="inverted"
      src="/brand/PALMI_logo_inverse.svg"
      :alt="$t('app.name')"
      :width="WIDTH"
      :height="HEIGHT"
      class="block"
      data-test="app-logo-inverse"
    >
    <template v-else>
      <img src="/brand/PALMI_logo_couleur.svg" :alt="$t('app.name')" :width="WIDTH" :height="HEIGHT" class="block dark:hidden" data-test="app-logo-couleur">
      <img src="/brand/PALMI_logo_inverse.svg" :alt="$t('app.name')" :width="WIDTH" :height="HEIGHT" class="hidden dark:block" data-test="app-logo-inverse">
    </template>
  </div>
</template>
