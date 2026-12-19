// Table de l'onboarding d'une structure (issue #253), dans le schéma `auth` de la console : créée par la
// migration de Better Auth (`getMigrations`), comme la facturation. Migration additive : une table nouvelle,
// aucune colonne modifiée ailleurs. Aucune route n'est montée par ce plugin.
//
// Conservation (AUTH_TABLE_FATES, ADR 0034) : `organization`. La ligne porte `userId` (supprimée avec le
// compte s'il est supprimé) puis, une fois la structure activée, `organizationId` (supprimée avec
// l'organisation résiliée, à J+30). Un onboarding jamais signé est supprimé après
// `ONBOARDING_ABANDONED_DAYS` jours sans activité (conservation.ts).
//
// Archive (CONTRACT_ARCHIVE_TABLE, migration additive : une seconde table nouvelle, aucune colonne modifiée
// ailleurs) : copie du PDF signé et de la preuve de signature, prise à l'activation. Elle SURVIT à
// l'organisation : ni clé étrangère, ni suppression avec l'organisation à J+30 (fate `archive`, exclue de
// `purgeOrganizationAccounts`). `retainUntil` est posé à la fin du contrat + 5 ans ; passé ce terme, la purge
// de la console la supprime. Aucune route n'y donne accès : lecture par l'opérateur de l'instance seulement.
// Une colonne ajoutée à `structureOnboarding` : `esignCancelCount` (annulations de demande de signature).
//
// Entreprises hors de France (issue #263, ADR 0037), colonnes facultatives ajoutées (migration additive) :
// `country`, `companyIdKind`, `companyId`, `verification`, `verificationSource`, `reviewedBy`, `reviewedAt`,
// `reviewNote` ; à l'archive : `country`, `companyId`. Lignes de #253 : `country` vide = France,
// `verification` vide = vérifiée. Hors de France, `siren` (obligatoire, la migration n'enlève pas un NOT NULL)
// vaut la chaîne vide.
//
// Les PDF (contrat envoyé, contrat signé, piste d'audit du prestataire) sont gardés en base64 avec leur
// empreinte SHA-256 : Openapi supprime le document signé trois mois après la signature.
import type { BetterAuthPlugin } from 'better-auth'

export const ONBOARDING_TABLE = 'structureOnboarding'
/** Archive du contrat signé (décision du 19/12/2026) : conservée 5 ans après la fin du contrat. */
export const CONTRACT_ARCHIVE_TABLE = 'structureContractArchive'

const optional = (type: 'string' | 'date' | 'number') => ({ type, required: false }) as const

export function onboardingSchemaPlugin(): BetterAuthPlugin {
  return {
    id: 'rmm-onboarding-schema',
    schema: {
      [ONBOARDING_TABLE]: {
        fields: {
          userId: { type: 'string', required: true, references: { model: 'user', field: 'id', onDelete: 'cascade' } },
          // draft → sending → signing → completing → completed ; ou declined / failed ; signing → cancelling → draft.
          status: { type: 'string', required: true },
          locale: { type: 'string', required: true },
          siren: { type: 'string', required: true },
          siret: optional('string'),
          companyName: { type: 'string', required: true },
          /** Fiche du registre au moment de la vérification (JSON). */
          companyRecord: { type: 'string', required: true },
          companyCheckedAt: { type: 'date', required: true },
          usage: optional('string'),
          signerFirstName: optional('string'),
          signerLastName: optional('string'),
          signerEmail: optional('string'),
          signerTitle: optional('string'),
          templateVersion: optional('string'),
          contractPdf: optional('string'),
          contractSha256: optional('string'),
          esignProvider: optional('string'),
          esignRequestId: optional('string'),
          esignState: optional('string'),
          sentAt: optional('date'),
          signedPdf: optional('string'),
          signedSha256: optional('string'),
          auditPdf: optional('string'),
          auditSha256: optional('string'),
          signedAt: optional('date'),
          organizationId: optional('string'),
          activatedAt: optional('date'),
          /** Demandes de signature annulées (mauvais signataire) : bornées, chaque renvoi est facturé. */
          esignCancelCount: optional('number'),
          /** Pays (ISO 3166-1 alpha-2) ; vide = France. */
          country: optional('string'),
          /** `vat`, `gb_company` ou `registration` (hors de France). */
          companyIdKind: optional('string'),
          companyId: optional('string'),
          /** `verified`, `pending_review` ou `rejected` ; vide = vérifiée (registre français). */
          verification: optional('string'),
          /** `vies`, `companies_house` ou `declared`. */
          verificationSource: optional('string'),
          /** Administrateur de l'instance qui a revu la déclaration (identifiant du compte). */
          reviewedBy: optional('string'),
          reviewedAt: optional('date'),
          /** Motif d'un refus, montré à la structure. */
          reviewNote: optional('string'),
          createdAt: { type: 'date', required: true },
          updatedAt: { type: 'date', required: true },
        },
      },
      [CONTRACT_ARCHIVE_TABLE]: {
        fields: {
          /** Identifiant de l'onboarding d'origine (une archive par onboarding). */
          onboardingId: { type: 'string', required: true, unique: true },
          /** Organisation créée par la signature : aucune clé étrangère, l'archive lui survit. */
          organizationId: optional('string'),
          siren: { type: 'string', required: true },
          companyName: { type: 'string', required: true },
          templateVersion: optional('string'),
          contractSha256: optional('string'),
          signedPdf: { type: 'string', required: true },
          signedSha256: { type: 'string', required: true },
          auditPdf: { type: 'string', required: true },
          auditSha256: { type: 'string', required: true },
          signedAt: optional('date'),
          /** Pays et identifiant hors de France (ADR 0037) ; vides pour une structure française. */
          country: optional('string'),
          companyId: optional('string'),
          /** Fin de conservation = fin du contrat + 5 ans ; vide tant que le contrat court. */
          retainUntil: optional('date'),
          createdAt: { type: 'date', required: true },
        },
      },
    },
  }
}
