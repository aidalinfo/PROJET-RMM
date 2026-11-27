// Tests de composants et de pages (job `node`) : l'application Nuxt réelle (auto-imports, i18n, Nuxt UI)
// dans un DOM happy-dom, avec l'API Rust simulée (tests/component/helpers.ts).
import { defineVitestConfig } from '@nuxt/test-utils/config'

export default defineVitestConfig({
  test: {
    include: ['tests/component/**/*.spec.ts'],
    environment: 'nuxt',
    environmentOptions: {
      nuxt: {
        domEnvironment: 'happy-dom',
      },
    },
    testTimeout: 30000,
    // Doublure de la route des icônes (voir le fichier) : pas de journal différé après le dernier test.
    setupFiles: ['tests/component/setup.ts'],
  },
})
