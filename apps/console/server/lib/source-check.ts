// Contrôle au démarrage du source annoncé (AGPL-3.0 § 13, issue #257, avis de relecture du 2026-12-19).
//
// Ce contrôle ne vérifie que la FORME de la configuration (dépôt https + commit ou tag) : il n'établit ni que le dépôt
// est accessible à tous, ni que le lien répond, ni que le code correspond à l'image. Cette preuve est faite à la
// construction des releases (build/licences/verifier-source-distant.sh) et à la livraison
// (tools/release/verifier-livraison.sh) ; voir docs/exploitation/licences.md.
//
// Une console modifiée, accessible à distance, doit offrir à ses utilisateurs le source correspondant : sans lien
// valide, elle ne doit pas servir de requêtes. Règle (avis de relecture du 2026-12-19) :
//   - source configuré                                  → rien ;
//   - source NON configuré et NODE_ENV=production        → REFUS de démarrer (code de sortie 1, bandeau dans les journaux),
//     SANS exception pour la boucle locale : ni l'URL (BETTER_AUTH_URL) ni l'adresse d'écoute ne prouvent que la console
//     n'est pas jointe de l'extérieur (un proxy peut relayer Internet vers 127.0.0.1) ;
//   - source non configuré, autre NODE_ENV (développement, test) → bandeau d'avertissement, démarrage permis.
// Aucune échappatoire par variable d'environnement, en production ou non : une installation locale qui tourne en
// production renseigne NUXT_PUBLIC_SOURCE_REPOSITORY (+ NUXT_PUBLIC_SOURCE_COMMIT ou NUXT_PUBLIC_SOURCE_REF).
import { buildSourceLinks, type SourcePublicConfig } from '../../app/utils/source-code'

export interface SourceCheck {
  /** `ok` : source configuré ; `warn` : non configuré, démarrage permis ; `refuse` : non configuré, démarrage refusé. */
  verdict: 'ok' | 'warn' | 'refuse'
  /** Lignes à journaliser (vide si `ok`). */
  lines: string[]
}

export function checkSource(source: SourcePublicConfig | undefined, env: { nodeEnv?: string }): SourceCheck {
  const links = buildSourceLinks(source)
  if (links.state === 'tag' || links.state === 'commit') return { verdict: 'ok', lines: [] }
  const refuse = env.nodeEnv === 'production'
  const lines = [
    '==============================================================================',
    `[source] SOURCE NON CONFIGURÉ (état « ${links.state} ») : la console ne peut pas afficher le lien vers son code source (AGPL-3.0 § 13).`,
    '[source] Renseignez NUXT_PUBLIC_SOURCE_REPOSITORY (https://…) et NUXT_PUBLIC_SOURCE_COMMIT (SHA, 40 caractères) ou NUXT_PUBLIC_SOURCE_REF (refs/tags/vX.Y.Z).',
    '[source] Source exact en bref : docs/exploitation/licences.md, section « Contrôle au démarrage de la console ».',
    refuse
      ? '[source] REFUS DE DÉMARRER : production sans lien vers le source (aucune exception, même en boucle locale : un proxy peut relayer Internet vers elle). Aucune requête ne sera servie.'
      : '[source] Démarrage permis (hors production) : ne pas exposer cette console à distance dans cet état.',
    '==============================================================================',
  ]
  return { verdict: refuse ? 'refuse' : 'warn', lines }
}
