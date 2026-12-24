// Tests d'intégration : Better Auth réel sur PostgreSQL (DATABASE_URL fournie par le service
// `postgres` du job). Sans base, la suite ÉCHOUE (tests/integration/setup.ts) : jamais de saut silencieux.
import { fileURLToPath } from 'node:url'

import { defineConfig } from 'vitest/config'

export default defineConfig({
  // Sans lecture de tsconfig (il ne pointe que vers `.nuxt/`, absent dans l'étape `test-files` de la CI) :
  // même réglage et même raison que vitest.config.ts.
  oxc: { tsconfig: false } as never,
  resolve: {
    alias: {
      '#shared': fileURLToPath(new URL('./shared', import.meta.url)),
      '~': fileURLToPath(new URL('./app', import.meta.url)),
    },
  },
  test: {
    include: ['tests/integration/**/*.spec.ts'],
    environment: 'node',
    setupFiles: ['tests/integration/setup.ts'],
    fileParallelism: false,
    testTimeout: 30_000,
    hookTimeout: 60_000,
  },
})
