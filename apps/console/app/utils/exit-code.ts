// Couleur d'un code de sortie et du bilan d'une exécution (recette du 8/12, #125, règle F), au bureau
// comme au téléphone : seul le texte passe en rouge d'erreur (`--err`), la pastille d'état reste ; le
// code 0 reste neutre, jamais en vert.
import type { Schemas } from '@rmm/api-client'

export type ResultCounts = Schemas['ExecutionResultCountsDto']

/**
 * Le code de sortie s'affiche en rouge d'erreur.
 *
 * Sans état calculé (exécution de script : seul 0 réussit), tout code différent de 0 est un échec.
 * Avec un état calculé (déploiement d'un paquet, qui déclare ses codes de réussite), la couleur suit
 * cet état et non le chiffre : `3010` réussi reste neutre, `0` en échec passe en rouge.
 */
export function exitCodeIsError(exitCode: number | null | undefined, failed?: boolean): boolean {
  if (failed !== undefined) return failed
  return exitCode !== null && exitCode !== undefined && exitCode !== 0
}

/** Le bilan d'une exécution s'affiche en rouge d'erreur : au moins une machine a échoué. */
export function resultIsError(counts: ResultCounts | null | undefined): boolean {
  return !!counts && counts.failed > 0
}
