<script setup lang="ts">
// Paramètres : à partir de 640 px, la page mène au profil, première section, avec le menu à gauche. Au
// téléphone (sous 640 px, #125), elle liste les sections ; chacune s'ouvre sur sa propre page.
const { t } = useI18n()
useBreadcrumbs(['nav.settings'])
useHead({ title: () => t('settings.title') })

/** Seuil unique du téléphone (`min-[640px]:`, comme les listes en fiches). */
const DESKTOP_QUERY = '(min-width: 640px)'
const desktop = import.meta.client && (window.matchMedia?.(DESKTOP_QUERY).matches ?? false)
if (desktop) await navigateTo('/settings/profile', { replace: true })

// Fenêtre élargie au-delà du seuil pendant que la liste est affichée : même règle qu'à l'ouverture.
let query: MediaQueryList | null = null
function onChange(event: MediaQueryListEvent) {
  if (event.matches) void navigateTo('/settings/profile', { replace: true })
}
onMounted(() => {
  query = window.matchMedia?.(DESKTOP_QUERY) ?? null
  query?.addEventListener('change', onChange)
})
onBeforeUnmount(() => query?.removeEventListener('change', onChange))
</script>

<template>
  <SettingsShell v-if="!desktop" list />
</template>
