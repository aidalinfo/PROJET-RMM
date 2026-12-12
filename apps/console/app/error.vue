<script setup lang="ts">
// Page d'erreur de la console (#125, point 2) : en français ou en anglais selon la langue choisie, dans la
// charte, à la place de la page Nuxt par défaut en anglais. Nuxt la rend hors de `app.vue` : elle repose
// donc `UApp` et la langue de la page elle-même.
// Gabarit (arbitrage du 9/12) : connecté, toute erreur s'affiche dans la coque de la console (barre
// latérale, en-tête). Le gabarit de connexion, qui n'appelle aucune API, ne sert que si la coque ne peut
// pas se charger : session illisible ou serveur injoignable, ou coque qui échoue elle-même à son montage
// (erreur capturée ici, la page bascule alors sur le gabarit de connexion au lieu de boucler).
import * as uiLocales from '@nuxt/ui/locale'
import type { NuxtError } from '#app'

import { authClient } from '~/utils/auth-client'

const props = defineProps<{ error: NuxtError }>()
const { t, locale } = useI18n()
const uiLocale = computed(() => (locale.value === 'en' ? uiLocales.en : uiLocales.fr))
const route = useRoute()

const status = computed(() => props.error?.statusCode ?? 500)
const kind = computed(() => (status.value === 404 ? 'notFound' : status.value === 403 ? 'forbidden' : 'generic'))

const session = await authClient.getSession().then((r) => r.data, () => null)
const layout = ref<'default' | 'auth'>(session ? 'default' : 'auth')
onErrorCaptured(() => {
  if (layout.value !== 'default') return
  layout.value = 'auth'
  return false
})

useBreadcrumbs([`errorPage.${kind.value}.title`])
useHead({ htmlAttrs: { lang: locale }, title: () => t(`errorPage.${kind.value}.title`) })
// Rendue à la place de `app.vue` : même titre d'onglet « {titre} · PALMI » (utils/page-title.ts).
useTitleTemplate()

function home() {
  void clearError({ redirect: '/' })
}
function retry() {
  window.location.reload()
}
</script>

<template>
  <UApp :locale="uiLocale" :toaster="{ position: 'bottom-right', duration: 2600 }">
    <NuxtLayout :name="layout">
      <div class="flex flex-col items-center gap-5 py-12 text-center" :class="layout === 'auth' ? 'py-0!' : ''" data-test="error-page">
        <span class="size-14 grid place-items-center rounded-full bg-(--surface-2) text-(--text-2)">
          <RmmIcon :name="kind === 'notFound' ? 'search' : kind === 'forbidden' ? 'lock' : 'error'" :size="28" />
        </span>
        <div class="flex flex-col gap-2 max-w-[460px]">
          <span class="font-mono text-small text-(--text-3)" data-test="error-status">{{ $t('errorPage.code', { code: status }) }}</span>
          <h1 class="rmm-h1" data-test="error-title">{{ $t(`errorPage.${kind}.title`) }}</h1>
          <p class="m-0 text-(--text-2)" data-test="error-text">{{ $t(`errorPage.${kind}.text`, { path: route.path }) }}</p>
        </div>
        <div class="flex gap-2.5 flex-wrap justify-center">
          <button v-if="kind === 'generic'" type="button" class="rmm-btn" data-test="error-reload" @click="retry">{{ $t('common.retry') }}</button>
          <button type="button" class="rmm-btn rmm-btn--primary" data-test="error-home" @click="home">
            <RmmIcon name="arrow-back" :size="18" />{{ $t('errorPage.home') }}
          </button>
        </div>
      </div>
    </NuxtLayout>
  </UApp>
</template>
