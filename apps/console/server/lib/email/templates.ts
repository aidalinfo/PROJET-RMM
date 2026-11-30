// Remplissage des courriels compilés par Maizzle (apps/console/emails, `pnpm email:build`) : le HTML
// est figé dans compiled.generated.ts, le serveur n'en remplace que les jetons `[[clef]]`. Maizzle
// n'est jamais chargé à l'exécution.

import { COMPILED_EMAILS, type CompiledEmailName } from './compiled.generated'

export type { CompiledEmailName }

export function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c] ?? c)
}

/**
 * Remplace les jetons `[[clef]]` du courriel `name`. Chaque valeur est échappée ici (noms et
 * organisations sont des saisies) ; une clé absente devient une chaîne vide, aucun jeton ne part.
 */
export function fillEmail(name: CompiledEmailName, vars: Record<string, string>): string {
  return COMPILED_EMAILS[name].replace(/\[\[(\w+)\]\]/g, (_, key: string) => escapeHtml(vars[key] ?? ''))
}
