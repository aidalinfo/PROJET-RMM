// Adresses des pages juridiques, dérivées de l'URL de base configurée (`NUXT_PUBLIC_LEGAL_BASE_URL`,
// docs/exploitation/pages-juridiques.md), jamais écrites dans le code. Commun à la console (liens de pied de
// page) et à son serveur (documents à accepter à l'inscription, ADR 0035).
import type { LegalDocument } from './signup'

function isLoopback(hostname: string): boolean {
  return hostname === 'localhost' || hostname.endsWith('.localhost') || hostname === '[::1]' || /^127(?:\.\d{1,3}){3}$/.test(hostname)
}

/**
 * URL de base valide, terminée par `/` : `https://` (ou `http://` en boucle locale, pour l'aperçu), sans
 * identifiants, requête ni fragment. Toute autre valeur : `null`, plutôt qu'un lien douteux.
 */
export function parseLegalBaseUrl(value: string | undefined): URL | null {
  const raw = value?.trim()
  if (!raw) return null
  let base: URL
  try {
    base = new URL(raw)
  } catch {
    return null
  }
  const secure = base.protocol === 'https:' || (base.protocol === 'http:' && isLoopback(base.hostname))
  if (!secure || base.username || base.password || base.search || base.hash) return null
  if (!base.pathname.endsWith('/')) base.pathname = `${base.pathname}/`
  return base
}

/** Page de chaque document accepté à l'inscription (fichiers de apps/landing/juridique/). */
export const LEGAL_DOCUMENT_PATHS: Readonly<Record<LegalDocument, string>> = {
  cgu: 'juridique/cgu.html',
  cgv: 'juridique/cgv.html',
  privacy: 'juridique/confidentialite.html',
  dpa: 'juridique/annexe-rgpd.html',
}

/** Adresse de chaque document, ou `null` sans URL de base valide. */
export function legalDocumentLinks(baseUrl: string | undefined): Record<LegalDocument, string> | null {
  const base = parseLegalBaseUrl(baseUrl)
  if (!base) return null
  const href = (document: LegalDocument) => new URL(LEGAL_DOCUMENT_PATHS[document], base).toString()
  return { cgu: href('cgu'), cgv: href('cgv'), privacy: href('privacy'), dpa: href('dpa') }
}
