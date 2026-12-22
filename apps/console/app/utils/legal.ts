// Liens vers les pages juridiques du service hébergé (issues #142 à #146), servies par la page publique
// (apps/landing/juridique/). Leur adresse vient de l'URL de base configurée (`NUXT_PUBLIC_LEGAL_BASE_URL`,
// docs/exploitation/pages-juridiques.md), jamais d'une adresse écrite dans le code. Vide, ou invalide : aucun
// lien. Une installation auto-hébergée n'affiche donc pas les conditions du service hébergé de l'éditeur.

import { parseLegalBaseUrl } from '#shared/legal-links'

/** `runtimeConfig.public.legal`. */
export interface LegalPublicConfig {
  baseUrl?: string
}

export type LegalPage = 'notice' | 'privacy' | 'terms' | 'sales'

export interface LegalLink {
  page: LegalPage
  href: string
}

/** Chemin de chaque page sous l'URL de base (fichiers de apps/landing/juridique/). */
export const LEGAL_PATHS: Record<LegalPage, string> = {
  notice: 'juridique/mentions-legales.html',
  privacy: 'juridique/confidentialite.html',
  terms: 'juridique/cgu.html',
  sales: 'juridique/cgv.html',
}

/**
 * Liens à afficher pour une URL de base : `https://` (ou `http://` en boucle locale, pour l'aperçu), sans
 * identifiants, requête ni fragment. Toute autre valeur donne une liste vide plutôt qu'un lien douteux.
 */
export function legalLinks(config: LegalPublicConfig | undefined): LegalLink[] {
  const base = parseLegalBaseUrl(config?.baseUrl)
  if (!base) return []
  return (Object.keys(LEGAL_PATHS) as LegalPage[]).map((page) => ({ page, href: new URL(LEGAL_PATHS[page], base).toString() }))
}
