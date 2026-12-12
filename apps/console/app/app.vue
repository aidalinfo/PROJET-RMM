<script setup lang="ts">
import * as uiLocales from '@nuxt/ui/locale'

const { locale } = useI18n()
const uiLocale = computed(() => (locale.value === 'en' ? uiLocales.en : uiLocales.fr))

useHead({ htmlAttrs: { lang: locale } })
// Titre d'onglet « {titre} · PALMI » de toute la console (utils/page-title.ts).
useTitleTemplate()
</script>

<template>
  <UApp :locale="uiLocale" :toaster="{ position: 'bottom-right', duration: 2600 }">
    <NuxtLayout>
      <NuxtPage />
    </NuxtLayout>
  </UApp>
</template>
