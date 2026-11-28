// Tests unitaires (job `console`, sans base de données). Les tests d'intégration ont leur propre
// configuration (vitest.integration.config.ts) et tournent dans le job à services.
import { fileURLToPath } from 'node:url'

import vue from '@vitejs/plugin-vue'
import { defineConfig } from 'vitest/config'

export default defineConfig({
  // Transformation TypeScript (oxc) SANS lecture de tsconfig : le tsconfig.json de la console ne fait que
  // pointer vers `.nuxt/tsconfig.*.json`, générés par `nuxt prepare`, et oxc échoue quand ils manquent
  // (« Failed to load tsconfig '.nuxt/tsconfig.app.json' »), pour les .ts comme pour le <script lang="ts">
  // des composants (@vitejs/plugin-vue reprend ces options). Les specs tournent ainsi sans `.nuxt/` : CI
  // Sève, étape `test-files` placée avant toute étape qui le produit (.seve/workflows/checks.yml). Option
  // d'exécution d'oxc que le type `OxcOptions` de Vite omet, d'où la conversion.
  oxc: { tsconfig: false } as never,
  // Composants testés avec @vue/test-utils (environnement happy-dom, déclaré par fichier).
  plugins: [vue()],
  resolve: {
    alias: {
      '#shared': fileURLToPath(new URL('./shared', import.meta.url)),
      '~': fileURLToPath(new URL('./app', import.meta.url)),
    },
  },
  test: {
    include: ['tests/unit/**/*.spec.ts'],
    environment: 'node',
  },
})
