// Tests unitaires (job `node`, sans base de données). Les tests d'intégration ont leur propre
// configuration (vitest.integration.config.ts) et tournent dans le job à services.
import { fileURLToPath } from 'node:url'

import vue from '@vitejs/plugin-vue'
import { defineConfig } from 'vitest/config'

export default defineConfig({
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
