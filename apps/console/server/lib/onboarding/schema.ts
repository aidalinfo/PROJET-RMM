// Table de l'onboarding d'une structure (issue #253), dans le schéma `auth` de la console : créée par la
// migration de Better Auth (`getMigrations`), comme la facturation. Migration additive : une table nouvelle,
// aucune colonne modifiée ailleurs. Aucune route n'est montée par ce plugin.
//
// Conservation (AUTH_TABLE_FATES, ADR 0034) : `organization`. La ligne porte `userId` (supprimée avec le
// compte s'il est supprimé) puis, une fois la structure activée, `organizationId` (supprimée avec
// l'organisation résiliée, à J+30). Un onboarding jamais signé est supprimé après
// `ONBOARDING_ABANDONED_DAYS` jours sans activité (conservation.ts).
//
// Les PDF (contrat envoyé, contrat signé, piste d'audit du prestataire) sont gardés en base64 avec leur
// empreinte SHA-256 : Openapi supprime le document signé trois mois après la signature.
import type { BetterAuthPlugin } from 'better-auth'

export const ONBOARDING_TABLE = 'structureOnboarding'

const optional = (type: 'string' | 'date') => ({ type, required: false }) as const

export function onboardingSchemaPlugin(): BetterAuthPlugin {
  return {
    id: 'rmm-onboarding-schema',
    schema: {
      [ONBOARDING_TABLE]: {
        fields: {
          userId: { type: 'string', required: true, references: { model: 'user', field: 'id', onDelete: 'cascade' } },
          // draft → sending → signing → completing → completed ; ou declined / failed.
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
          createdAt: { type: 'date', required: true },
          updatedAt: { type: 'date', required: true },
        },
      },
    },
  }
}
