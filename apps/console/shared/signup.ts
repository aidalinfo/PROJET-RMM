// Inscription libre (ADR 0035, lot L3) : ce que la page et le serveur partagent.

/** Documents acceptés à la création de l'organisation ; chaque acceptation est une ligne de `legalAcceptance`. */
export const LEGAL_DOCUMENTS = ['cgu', 'cgv', 'privacy', 'dpa'] as const
export type LegalDocument = (typeof LEGAL_DOCUMENTS)[number]

/** Cases du formulaire, jamais pré-cochées, et documents que chacune accepte (ADR 0035 § 1). */
export const SIGNUP_CONSENTS = {
  terms: ['cgu', 'cgv'],
  privacy: ['privacy', 'dpa'],
} as const satisfies Record<string, readonly LegalDocument[]>

export const ORGANIZATION_NAME_MAX = 100
export const PERSON_NAME_MAX = 100

/** Origine d'une organisation créée par inscription libre (`metadata.rmm.origin`), non modifiable par l'API. */
export const SELF_SERVICE_ORIGIN = 'self_service'

/** Validité du lien d'inscription, en heures. */
export const SIGNUP_LINK_HOURS = 24

/** Délai entre deux envois du lien, côté page comme côté serveur (secondes). */
export const SIGNUP_RESEND_SECONDS = 60

const LINK_FRAGMENT = 'jeton'

/** Page du lien d'inscription. Le jeton est dans le fragment, que le navigateur n'envoie à aucun serveur. */
export function signupLinkPath(token: string): string {
  return `/inscription#${LINK_FRAGMENT}=${token}`
}

/** Jeton porté par le fragment d'une adresse (`#jeton=…`), ou `null`. */
export function signupLinkToken(hash: string): string | null {
  return new URLSearchParams(hash.replace(/^#/, '')).get(LINK_FRAGMENT) || null
}

/** Réponse de `GET /api/public/signup` et `GET /api/console/signup` (404 quand rien n'est proposé). */
export interface SignupInfo {
  documents: Record<LegalDocument, string>
  /** La case facultative « nouvelles par e-mail » a une liste où inscrire la personne. */
  newsletter: boolean
}

/** Métadonnées d'une organisation (objet, ou JSON stocké) : vient-elle de l'inscription libre ? */
export function isSelfServiceOrganization(metadata: unknown): boolean {
  let value = metadata
  if (typeof value === 'string') {
    try {
      value = JSON.parse(value)
    } catch {
      return false
    }
  }
  const rmm = value && typeof value === 'object' ? (value as { rmm?: unknown }).rmm : null
  return !!rmm && typeof rmm === 'object' && (rmm as { origin?: unknown }).origin === SELF_SERVICE_ORIGIN
}
