import { defineConfig } from '@maizzle/framework'

// Courriels de la console, compilés AU BUILD par `pnpm email:build` (emails/build.ts) : CSS inliné et
// purgé, HTML figé dans server/lib/email/compiled.generated.ts. Le serveur ne charge jamais Maizzle,
// il remplace les jetons `[[clef]]` (server/lib/email/templates.ts). `[[ ]]` et non `{{ }}`, réservé
// à l'interpolation Vue.
export default defineConfig({
  content: ['templates/**/*.vue'],
  components: { source: ['components'] },
  css: { inline: true, purge: true },
  html: { format: true },
})
