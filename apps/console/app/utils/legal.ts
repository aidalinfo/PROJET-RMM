// Liens vers les pages juridiques du service hébergé (issues #142 à #146), servies par la page publique
// (apps/landing/juridique/). Leur adresse vient de l'URL de base configurée (`NUXT_PUBLIC_LEGAL_BASE_URL`,
// docs/exploitation/pages-juridiques.md), jamais d'une adresse écrite dans le code. Vide, ou invalide : aucun
// lien. Une installation auto-hébergée n'affiche donc pas les conditions du service hébergé de l'éditeur.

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

function isLoopback(hostname: string): boolean {
  return hostname === 'localhost' || hostname.endsWith('.localhost') || hostname === '[::1]' || /^127(?:\.\d{1,3}){3}$/.test(hostname)
}

/**
 * Liens à afficher pour une URL de base : `https://` (ou `http://` en boucle locale, pour l'aperçu), sans
 * identifiants, requête ni fragment. Toute autre valeur donne une liste vide plutôt qu'un lien douteux.
 */
export function legalLinks(config: LegalPublicConfig | undefined): LegalLink[] {
  const raw = config?.baseUrl?.trim()
  if (!raw) return []
  let base: URL
  try {
    base = new URL(raw)
  } catch {
    return []
  }
  const secure = base.protocol === 'https:' || (base.protocol === 'http:' && isLoopback(base.hostname))
  if (!secure || base.username || base.password || base.search || base.hash) return []
  if (!base.pathname.endsWith('/')) base.pathname = `${base.pathname}/`
  return (Object.keys(LEGAL_PATHS) as LegalPage[]).map((page) => ({ page, href: new URL(LEGAL_PATHS[page], base).toString() }))
}
