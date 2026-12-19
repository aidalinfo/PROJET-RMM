// Onboarding d'une structure (issue #253) : machine d'état et règles. Aucune dépendance à h3 ni à Nuxt :
// les routes (handlers.ts) et les tests d'intégration branchent les mêmes fonctions.
//
// États (colonne `status`) :
//   draft ──(contrat envoyé)──▶ sending ──▶ signing ──(signé, relu chez le prestataire)──▶ completing ──▶ completed
//     ▲                            │            └──(refus / erreur du prestataire)──▶ declined / failed
//     └──(échec de l'envoi)────────┘            │
//     ▲                                          └──(annulation demandée)──▶ cancelling ──(annulée chez le prestataire)──▶ draft
//     └───────────────────────────────────────────────────────────────────────────────────┘
//
// - `draft` : fiche du registre vérifiée (SIREN/SIRET, clé de Luhn, entreprise active) ; usage à choisir.
// - `sending` : réservation AVANT l'appel au prestataire, qui facture la demande dès sa création : deux clics
//   ne créent jamais deux demandes. Une réservation restée sans demande (arrêt du serveur) revient à `draft`.
// - `signing` : demande créée ; l'état est RELU chez le prestataire (`reconcile`), à l'ouverture de la page,
//   par interrogation ou sur callback. Le corps d'un callback ne sert qu'à désigner la demande.
// - `completing` : signature confirmée, prise par UN seul appel (`update … where status = 'signing'`) :
//   archivage du PDF signé et de la piste d'audit (supprimés chez Openapi à trois mois), puis création de
//   l'organisation. Un échec rend la ligne à `signing` ; la reprise retrouve l'organisation par son slug,
//   dérivé de l'onboarding : jamais deux organisations pour un contrat.
// - `cancelling` : signataire mal saisi (décision du 19/12/2026). L'annulation est prise par un seul appel
//   (`signing → cancelling`), puis demandée au prestataire, qui doit la CONFIRMER (état relu). Confirmée : retour
//   à `draft`, signataire et contrat effacés, demande archivée à l'audit ; le renvoi crée (et facture) une nouvelle
//   demande, au plus `MAX_SIGNATURE_CANCELLATIONS` fois. Refusée ou impossible : retour à `signing`, rien n'est
//   perdu ; si le signataire avait signé entre-temps, la relecture poursuit l'activation. Sans
//   confirmation, jamais de nouvelle demande : pas de double facturation involontaire.
// - `completed` : organisation créée, propriétaire = l'utilisateur qui a mené l'onboarding.
//
// L'organisation n'existe qu'après la signature : une organisation « en attente » serait active de fait
// (session, JWT, rmm-server). L'usage est posé dans `metadata.rmm.usage`, jamais dans `kind` (`internal`
// désigne l'organisation gratuite de l'instance, billing.ts).
//
// Cloisonnement : un onboarding appartient à un UTILISATEUR ; chaque requête le filtre par `userId`, sauf la
// réconciliation déclenchée par un callback, qui ne rend rien à l'appelant.
//
// Audit (S8) : chaque étape au journal de l'instance (aucune organisation encore), l'activation au journal
// de l'organisation créée.

import { createHash, randomBytes } from 'node:crypto'

import type { Pool } from 'pg'

import type { AuditEntry, AuditResult, AuditSink } from '../audit'
import { CompanyLookupError, type CompanyRecord, type CompanyRegistry } from './company-registry'
import { CONTRACT_TEMPLATE_VERSION, renderContractPdf, type StructureUsage } from './contract-pdf'
import { ESignError, type ESignProvider } from './esign'
import { CONTRACT_ARCHIVE_TABLE, ONBOARDING_TABLE } from './schema'

export type OnboardingStatus = 'draft' | 'sending' | 'signing' | 'cancelling' | 'completing' | 'completed' | 'declined' | 'failed'
export type OnboardingLocale = 'fr' | 'en'
export type OnboardingDocumentKind = 'contract' | 'signed' | 'audit'

export const STRUCTURE_USAGES: readonly StructureUsage[] = ['internal', 'msp']
const OPEN_STATUSES: readonly OnboardingStatus[] = ['sending', 'signing', 'cancelling', 'completing']
/** Annulations d'une demande de signature par onboarding : chaque renvoi est facturé par le prestataire. */
export const MAX_SIGNATURE_CANCELLATIONS = 3
/** Annulation interrompue (arrêt du serveur) reprise au-delà de ce délai : retour à `signing`. */
const CANCELLING_LEASE_MINUTES = 2
/** Réservation d'envoi restée sans demande au-delà de ce délai : rendue à `draft`. */
const SENDING_LEASE_MINUTES = 10
/** Activation interrompue reprise au-delà de ce délai. */
const COMPLETING_LEASE_MINUTES = 2

export type OnboardingErrorCode =
  | 'NOT_FOUND'
  | 'INVALID_INPUT'
  | 'INVALID_STATE'
  | 'IN_PROGRESS'
  | 'COMPANY_INVALID_NUMBER'
  | 'COMPANY_NOT_FOUND'
  | 'COMPANY_INACTIVE'
  | 'COMPANY_RATE_LIMITED'
  | 'COMPANY_UNAVAILABLE'
  | 'ESIGN_UNAVAILABLE'
  | 'ESIGN_DISABLED'
  | 'CANCEL_LIMIT'
  | 'CANCEL_UNSUPPORTED'

export class OnboardingError extends Error {
  override name = 'OnboardingError'
  constructor(
    readonly code: OnboardingErrorCode,
    message: string,
    readonly retryAfterSeconds: number | null = null,
  ) {
    super(message)
  }
}

export interface OnboardingActor {
  userId: string
  email: string | null
  ip: string | null
}

export interface SignerInput {
  firstName: string
  lastName: string
  email: string
  title?: string | null
}

export interface OnboardingView {
  id: string
  status: OnboardingStatus
  locale: OnboardingLocale
  company: CompanyRecord
  companyCheckedAt: string
  usage: StructureUsage | null
  signer: { firstName: string; lastName: string; email: string; title: string | null } | null
  templateVersion: string | null
  contractSha256: string | null
  signedSha256: string | null
  auditSha256: string | null
  sentAt: string | null
  signedAt: string | null
  organizationId: string | null
  activatedAt: string | null
  /** Demandes de signature déjà annulées (renvoi au bon signataire). */
  cancellations: number
  /** Lien de signature, relu chez le prestataire, tant que la demande est en cours. */
  signingUrl: string | null
  createdAt: string
  updatedAt: string
}

export interface OnboardingDeps {
  /** Pool du schéma `auth` (table de l'onboarding, organisations). */
  pool: Pool
  audit: AuditSink
  registry: CompanyRegistry
  /** Prestataire de signature, ou `null` quand la signature n'est pas active : aucun appel n'est fait. */
  esign: ESignProvider | null
  /** Création de l'organisation par l'API serveur de Better Auth (`auth.api.createOrganization`). */
  createOrganization: (body: { name: string; slug: string; userId: string; metadata: Record<string, unknown> }) => Promise<{ id: string } | null>
  /** URL publique de la console : le service souscrit, cité au contrat. */
  serviceUrl: string
  now?: () => Date
}

interface Row {
  id: string
  userId: string
  status: OnboardingStatus
  locale: OnboardingLocale
  siren: string
  siret: string | null
  companyName: string
  companyRecord: string
  companyCheckedAt: Date
  usage: StructureUsage | null
  signerFirstName: string | null
  signerLastName: string | null
  signerEmail: string | null
  signerTitle: string | null
  templateVersion: string | null
  contractPdf: string | null
  contractSha256: string | null
  esignProvider: string | null
  esignRequestId: string | null
  esignState: string | null
  sentAt: Date | null
  signedPdf: string | null
  signedSha256: string | null
  auditPdf: string | null
  auditSha256: string | null
  signedAt: Date | null
  organizationId: string | null
  activatedAt: Date | null
  esignCancelCount: number | null
  createdAt: Date
  updatedAt: Date
}

const T = `"${ONBOARDING_TABLE}"`

function iso(d: Date | null): string | null {
  return d ? new Date(d).toISOString() : null
}

function sha256(bytes: Uint8Array): string {
  return createHash('sha256').update(bytes).digest('hex')
}

function b64(bytes: Uint8Array): string {
  return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString('base64')
}

export function isOnboardingId(value: unknown): value is string {
  return typeof value === 'string' && /^onb_[0-9a-f]{24}$/.test(value)
}

/** Slug de l'organisation : nom simplifié, suffixé par l'onboarding (unique et stable entre deux reprises). */
export function organizationSlug(name: string, onboardingId: string): string {
  const base = name
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 40)
    .replace(/-+$/g, '')
  return `${base || 'structure'}-${onboardingId.slice(-8)}`
}

const NAME_RE = /^[\p{L}\p{M}' .-]{1,80}$/u
const EMAIL_RE = /^[^\s@]{1,64}@[^\s@]{1,190}\.[^\s@]{2,}$/

/** Signataire validé (noms tels qu'ils figureront au contrat), ou `INVALID_INPUT`. */
export function validateSigner(input: unknown): Required<SignerInput> {
  const o = (input && typeof input === 'object' ? input : {}) as Record<string, unknown>
  const s = (v: unknown) => (typeof v === 'string' ? v.trim().replace(/\s+/g, ' ') : '')
  const firstName = s(o.firstName)
  const lastName = s(o.lastName)
  const email = s(o.email).toLowerCase()
  const title = s(o.title)
  const bad: string[] = []
  if (!NAME_RE.test(firstName)) bad.push('firstName')
  if (!NAME_RE.test(lastName)) bad.push('lastName')
  if (!EMAIL_RE.test(email) || email.length > 254) bad.push('email')
  if (title.length > 80 || /[<>]/.test(title)) bad.push('title')
  if (bad.length) throw new OnboardingError('INVALID_INPUT', `signataire invalide : ${bad.join(', ')}`)
  return { firstName, lastName, email, title: title || null }
}

export function parseLocale(value: unknown): OnboardingLocale {
  return value === 'en' ? 'en' : 'fr'
}

export function parseUsage(value: unknown): StructureUsage {
  if (typeof value === 'string' && (STRUCTURE_USAGES as readonly string[]).includes(value)) return value as StructureUsage
  throw new OnboardingError('INVALID_INPUT', 'usage attendu : internal ou msp')
}

function companyError(error: unknown): never {
  if (error instanceof CompanyLookupError) {
    const map: Record<CompanyLookupError['code'], OnboardingErrorCode> = {
      INVALID_NUMBER: 'COMPANY_INVALID_NUMBER',
      NOT_FOUND: 'COMPANY_NOT_FOUND',
      INACTIVE: 'COMPANY_INACTIVE',
      RATE_LIMITED: 'COMPANY_RATE_LIMITED',
      UNAVAILABLE: 'COMPANY_UNAVAILABLE',
    }
    throw new OnboardingError(map[error.code], error.message, error.retryAfterSeconds)
  }
  throw error
}

export function createOnboardingService(deps: OnboardingDeps) {
  const now = deps.now ?? (() => new Date())

  async function audit(action: string, result: AuditResult, actor: OnboardingActor | null, row: Pick<Row, 'id'>, details: Record<string, string | null>, organizationId: string | null = null) {
    const entry: AuditEntry = {
      occurredAt: now().toISOString(),
      action,
      result,
      actor: actor ? { userId: actor.userId, email: actor.email } : { userId: null, email: null, kind: 'system', system: 'esign' },
      organizationId,
      target: { type: 'structure_onboarding', id: row.id },
      ip: actor?.ip ?? null,
      details,
    }
    try {
      await deps.audit.record(entry)
    } catch (error) {
      // Une panne du journal ne doit pas défaire une étape déjà faite (signature, organisation créée).
      console.error('[onboarding] audit impossible', action, row.id, error)
    }
  }

  async function signingUrl(row: Row): Promise<string | null> {
    if (row.status !== 'signing' || !row.esignRequestId || !deps.esign) return null
    try {
      return (await deps.esign.getStatus(row.esignRequestId)).signingUrl
    } catch (error) {
      console.error('[onboarding] lien de signature illisible', row.id, error instanceof Error ? error.message : error)
      return null
    }
  }

  function view(row: Row, link: string | null = null): OnboardingView {
    return {
      id: row.id,
      status: row.status,
      locale: row.locale,
      company: JSON.parse(row.companyRecord) as CompanyRecord,
      companyCheckedAt: new Date(row.companyCheckedAt).toISOString(),
      usage: row.usage,
      signer: row.signerFirstName && row.signerLastName && row.signerEmail ? { firstName: row.signerFirstName, lastName: row.signerLastName, email: row.signerEmail, title: row.signerTitle } : null,
      templateVersion: row.templateVersion,
      contractSha256: row.contractSha256,
      signedSha256: row.signedSha256,
      auditSha256: row.auditSha256,
      sentAt: iso(row.sentAt),
      signedAt: iso(row.signedAt),
      organizationId: row.organizationId,
      activatedAt: iso(row.activatedAt),
      cancellations: row.esignCancelCount ?? 0,
      signingUrl: link,
      createdAt: new Date(row.createdAt).toISOString(),
      updatedAt: new Date(row.updatedAt).toISOString(),
    }
  }

  async function rowOf(userId: string, id: string): Promise<Row> {
    if (!isOnboardingId(id)) throw new OnboardingError('NOT_FOUND', 'onboarding introuvable')
    const res = await deps.pool.query<Row>(`select * from ${T} where "id" = $1 and "userId" = $2`, [id, userId])
    const row = res.rows[0]
    if (!row) throw new OnboardingError('NOT_FOUND', 'onboarding introuvable')
    return row
  }

  async function rowById(id: string): Promise<Row | null> {
    return (await deps.pool.query<Row>(`select * from ${T} where "id" = $1`, [id])).rows[0] ?? null
  }

  /** Activation : archive les PDF, crée (ou retrouve) l'organisation, termine. Appelée par un seul détenteur de `completing`. */
  async function complete(row: Row, actor: OnboardingActor | null): Promise<Row> {
    const requestId = row.esignRequestId as string
    const esign = deps.esign as ESignProvider
    try {
      let current = row
      if (!current.signedPdf || !current.auditPdf) {
        const signed = await esign.downloadSigned(requestId)
        const auditPdf = await esign.downloadAudit(requestId)
        const res = await deps.pool.query<Row>(
          `update ${T} set "signedPdf" = $2, "signedSha256" = $3, "auditPdf" = $4, "auditSha256" = $5, "signedAt" = coalesce("signedAt", $6), "updatedAt" = $6
            where "id" = $1 and "status" = 'completing' returning *`,
          [row.id, b64(signed), sha256(signed), b64(auditPdf), sha256(auditPdf), now()],
        )
        current = res.rows[0] ?? current
        await audit('onboarding.contract.signed', 'success', actor, row, { requestId, provider: row.esignProvider, signedSha256: current.signedSha256, auditSha256: current.auditSha256 })
      }

      const slug = organizationSlug(row.companyName, row.id)
      let organizationId = (await deps.pool.query<{ id: string }>(`select "id" from "organization" where "slug" = $1 limit 1`, [slug])).rows[0]?.id ?? null
      if (!organizationId) {
        const created = await deps.createOrganization({
          name: row.companyName.slice(0, 100),
          slug,
          userId: row.userId,
          metadata: { rmm: { kind: 'client', usage: row.usage, onboarding: row.id, siren: row.siren } },
        })
        if (!created) throw new Error('organisation non créée')
        organizationId = created.id
      }
      // Archive du contrat signé : survit à l'organisation (conservée 5 ans après la fin du contrat).
      await deps.pool.query(
        `insert into "${CONTRACT_ARCHIVE_TABLE}" ("id", "onboardingId", "organizationId", "siren", "companyName", "templateVersion", "contractSha256", "signedPdf", "signedSha256", "auditPdf", "auditSha256", "signedAt", "createdAt")
         select 'arc_' || o."id", o."id", $2, o."siren", o."companyName", o."templateVersion", o."contractSha256", o."signedPdf", o."signedSha256", o."auditPdf", o."auditSha256", o."signedAt", $3
           from ${T} o where o."id" = $1 and o."signedPdf" is not null and o."auditPdf" is not null
         on conflict ("onboardingId") do update set "organizationId" = excluded."organizationId"`,
        [row.id, organizationId, now()],
      )
      const done = await deps.pool.query<Row>(
        `update ${T} set "status" = 'completed', "organizationId" = $2, "activatedAt" = $3, "updatedAt" = $3 where "id" = $1 and "status" = 'completing' returning *`,
        [row.id, organizationId, now()],
      )
      const final = done.rows[0] ?? current
      await audit('onboarding.organization.activated', 'success', actor, row, { usage: row.usage, siren: row.siren, slug, onboardingId: row.id }, organizationId)
      return final
    } catch (error) {
      // Rendue à `signing` : la prochaine réconciliation reprend (organisation retrouvée par son slug).
      await deps.pool.query(`update ${T} set "status" = 'signing', "updatedAt" = $2 where "id" = $1 and "status" = 'completing'`, [row.id, now()])
      await audit('onboarding.organization.activated', 'failure', actor, row, { error: error instanceof Error ? error.message.slice(0, 200) : 'erreur' })
      throw error instanceof ESignError ? new OnboardingError('ESIGN_UNAVAILABLE', error.message) : error
    }
  }

  /**
   * Relit l'état chez le prestataire et fait avancer l'onboarding. Idempotente, sûre en concurrence : un
   * callback et une interrogation simultanés n'activent qu'une fois. Rend la ligne à jour et le lien de
   * signature s'il y a lieu.
   */
  async function reconcileRow(row: Row, actor: OnboardingActor | null): Promise<{ row: Row; link: string | null }> {
    if (row.status === 'sending') {
      const res = await deps.pool.query<Row>(
        `update ${T} set "status" = 'draft', "updatedAt" = $2 where "id" = $1 and "status" = 'sending' and "esignRequestId" is null
            and "updatedAt" < $2::timestamptz - make_interval(mins => ${SENDING_LEASE_MINUTES}) returning *`,
        [row.id, now()],
      )
      return { row: res.rows[0] ?? row, link: null }
    }
    if (row.status === 'cancelling') {
      const res = await deps.pool.query<Row>(
        `update ${T} set "status" = 'signing', "updatedAt" = $2 where "id" = $1 and "status" = 'cancelling'
            and "updatedAt" < $2::timestamptz - make_interval(mins => ${CANCELLING_LEASE_MINUTES}) returning *`,
        [row.id, now()],
      )
      return { row: res.rows[0] ?? row, link: null }
    }
    // Signature inactive (drapeau éteint, clés absentes) : aucun appel au prestataire, l'état reste tel quel.
    const esign = deps.esign
    if (!esign) return { row, link: null }
    if ((row.status !== 'signing' && row.status !== 'completing') || !row.esignRequestId) return { row, link: null }

    if (row.status === 'signing') {
      const status = await esign.getStatus(row.esignRequestId).catch((error: unknown) => {
        throw new OnboardingError('ESIGN_UNAVAILABLE', error instanceof Error ? error.message : 'prestataire injoignable')
      })
      if (status.state === 'pending') {
        if (status.providerState !== row.esignState) await deps.pool.query(`update ${T} set "esignState" = $2 where "id" = $1`, [row.id, status.providerState])
        return { row: { ...row, esignState: status.providerState }, link: status.signingUrl }
      }
      if (status.state === 'declined' || status.state === 'failed') {
        const res = await deps.pool.query<Row>(`update ${T} set "status" = $2, "esignState" = $3, "updatedAt" = $4 where "id" = $1 and "status" = 'signing' returning *`, [row.id, status.state, status.providerState, now()])
        const updated = res.rows[0]
        if (updated) await audit(`onboarding.contract.${status.state}`, 'failure', actor, row, { requestId: row.esignRequestId, providerState: status.providerState })
        return { row: updated ?? (await rowById(row.id)) ?? row, link: null }
      }
      await deps.pool.query(`update ${T} set "esignState" = $2 where "id" = $1`, [row.id, status.providerState])
    }

    // Signée : une seule prise de l'activation.
    const claimed = await deps.pool.query<Row>(
      `update ${T} set "status" = 'completing', "updatedAt" = $2 where "id" = $1
          and ("status" = 'signing' or ("status" = 'completing' and "updatedAt" < $2::timestamptz - make_interval(mins => ${COMPLETING_LEASE_MINUTES})))
        returning *`,
      [row.id, now()],
    )
    const mine = claimed.rows[0]
    if (!mine) return { row: (await rowById(row.id)) ?? row, link: null }
    return { row: await complete(mine, actor), link: null }
  }

  return {
    /** Fiche d'une entreprise, sans rien enregistrer (aperçu à la saisie). */
    async lookup(number: unknown): Promise<CompanyRecord> {
      if (typeof number !== 'string' || number.length > 40) throw new OnboardingError('COMPANY_INVALID_NUMBER', 'numéro SIREN ou SIRET invalide')
      return deps.registry.lookup(number).catch(companyError)
    },

    /** Onboardings de l'utilisateur, du plus récent au plus ancien. */
    async list(actor: OnboardingActor): Promise<OnboardingView[]> {
      const res = await deps.pool.query<Row>(`select * from ${T} where "userId" = $1 order by "createdAt" desc limit 20`, [actor.userId])
      return res.rows.map((r) => view(r))
    },

    /** Nouvel onboarding : la fiche est RELUE au registre par le serveur (rien n'est pris du navigateur). */
    async start(actor: OnboardingActor, number: unknown, locale: unknown): Promise<OnboardingView> {
      if (typeof number !== 'string' || number.length > 40) throw new OnboardingError('COMPANY_INVALID_NUMBER', 'numéro SIREN ou SIRET invalide')
      const open = await deps.pool.query<{ id: string }>(`select "id" from ${T} where "userId" = $1 and "status" = any($2::text[]) limit 1`, [actor.userId, OPEN_STATUSES])
      if (open.rows[0]) throw new OnboardingError('IN_PROGRESS', `un onboarding est déjà en cours (${open.rows[0].id})`)
      const company = await deps.registry.lookup(number).catch(companyError)
      const id = `onb_${randomBytes(12).toString('hex')}`
      const at = now()
      // Un seul brouillon par utilisateur : le précédent est remplacé.
      await deps.pool.query(`delete from ${T} where "userId" = $1 and "status" = 'draft'`, [actor.userId])
      const res = await deps.pool.query<Row>(
        `insert into ${T} ("id", "userId", "status", "locale", "siren", "siret", "companyName", "companyRecord", "companyCheckedAt", "createdAt", "updatedAt")
         values ($1, $2, 'draft', $3, $4, $5, $6, $7, $8, $8, $8) returning *`,
        [id, actor.userId, parseLocale(locale), company.siren, company.siret, company.name, JSON.stringify(company), at],
      )
      const row = res.rows[0] as Row
      await audit('onboarding.start', 'success', actor, row, { siren: company.siren, siret: company.siret, name: company.name })
      return view(row)
    },

    async setUsage(actor: OnboardingActor, id: string, usage: unknown): Promise<OnboardingView> {
      const value = parseUsage(usage)
      const row = await rowOf(actor.userId, id)
      const res = await deps.pool.query<Row>(`update ${T} set "usage" = $3, "updatedAt" = $4 where "id" = $1 and "userId" = $2 and "status" = 'draft' returning *`, [row.id, actor.userId, value, now()])
      const updated = res.rows[0]
      if (!updated) throw new OnboardingError('INVALID_STATE', `usage non modifiable à l'état « ${row.status} »`)
      await audit('onboarding.usage', 'success', actor, row, { usage: value })
      return view(updated)
    },

    /** Contrat généré puis envoyé à la signature. La demande est facturée par le prestataire : une seule par réservation. */
    async sendContract(actor: OnboardingActor, id: string, signerInput: unknown, locale: unknown): Promise<OnboardingView> {
      const esign = deps.esign
      if (!esign) throw new OnboardingError('ESIGN_DISABLED', 'signature électronique pas encore disponible')
      const signer = validateSigner(signerInput)
      const lang = parseLocale(locale)
      const row = await rowOf(actor.userId, id)
      const reserved = await deps.pool.query<Row>(
        `update ${T} set "status" = 'sending', "locale" = $3, "signerFirstName" = $4, "signerLastName" = $5, "signerEmail" = $6, "signerTitle" = $7, "updatedAt" = $8
          where "id" = $1 and "userId" = $2 and "status" = 'draft' and "usage" is not null returning *`,
        [row.id, actor.userId, lang, signer.firstName, signer.lastName, signer.email, signer.title, now()],
      )
      const mine = reserved.rows[0]
      if (!mine) throw new OnboardingError('INVALID_STATE', row.usage ? `contrat non envoyable à l'état « ${row.status} »` : 'usage à choisir avant le contrat')

      const company = JSON.parse(mine.companyRecord) as CompanyRecord
      let requestId: string
      let contractSha: string
      try {
        const contract = await renderContractPdf({
          locale: lang,
          serviceUrl: deps.serviceUrl,
          company,
          usage: mine.usage as StructureUsage,
          signer,
          onboardingId: mine.id,
          date: now(),
        })
        contractSha = sha256(contract.pdf)
        await deps.pool.query(`update ${T} set "templateVersion" = $2, "contractPdf" = $3, "contractSha256" = $4 where "id" = $1`, [mine.id, CONTRACT_TEMPLATE_VERSION, b64(contract.pdf), contractSha])
        const created = await esign.createRequest({
          title: `${company.name} — contrat`,
          document: { name: `contrat-${mine.id}.pdf`, pdf: contract.pdf },
          signer: { firstName: signer.firstName, lastName: signer.lastName, email: signer.email, locale: lang },
          placement: contract.placement,
          externalId: mine.id,
        })
        requestId = created.requestId
      } catch (error) {
        await deps.pool.query(`update ${T} set "status" = 'draft', "updatedAt" = $2 where "id" = $1 and "status" = 'sending'`, [mine.id, now()])
        const message = error instanceof Error ? error.message.slice(0, 200) : 'erreur'
        // Une panne réseau sur la création peut avoir créé (et facturé) une demande : signalé à l'audit.
        await audit('onboarding.contract.send', 'failure', actor, mine, { error: message, uncertain: error instanceof ESignError && error.code !== 'PROVIDER_REJECTED' ? 'true' : null })
        throw error instanceof ESignError ? new OnboardingError('ESIGN_UNAVAILABLE', message) : error
      }
      const sent = await deps.pool.query<Row>(
        `update ${T} set "status" = 'signing', "esignProvider" = $2, "esignRequestId" = $3, "sentAt" = $4, "updatedAt" = $4 where "id" = $1 and "status" = 'sending' returning *`,
        [mine.id, esign.name, requestId, now()],
      )
      const updated = sent.rows[0] ?? mine
      await audit('onboarding.contract.send', 'success', actor, mine, { provider: esign.name, requestId, templateVersion: CONTRACT_TEMPLATE_VERSION, contractSha256: contractSha, signerEmail: signer.email })
      return view(updated, await signingUrl(updated))
    },

    /**
     * Annule la demande de signature en cours (signataire mal saisi) pour la renvoyer au bon signataire.
     * Rend l'onboarding à `draft` SEULEMENT si le prestataire confirme l'annulation.
     */
    async cancelContract(actor: OnboardingActor, id: string): Promise<OnboardingView> {
      const esign = deps.esign
      if (!esign) throw new OnboardingError('ESIGN_DISABLED', 'signature électronique pas encore disponible')
      const row = await rowOf(actor.userId, id)
      const claimed = await deps.pool.query<Row>(
        `update ${T} set "status" = 'cancelling', "updatedAt" = $3 where "id" = $1 and "userId" = $2 and "status" = 'signing'
            and "esignRequestId" is not null and coalesce("esignCancelCount", 0) < ${MAX_SIGNATURE_CANCELLATIONS} returning *`,
        [row.id, actor.userId, now()],
      )
      const mine = claimed.rows[0]
      if (!mine) {
        if (row.status === 'signing' && (row.esignCancelCount ?? 0) >= MAX_SIGNATURE_CANCELLATIONS) throw new OnboardingError('CANCEL_LIMIT', `déjà ${MAX_SIGNATURE_CANCELLATIONS} demandes annulées : contactez le support`)
        throw new OnboardingError('INVALID_STATE', `demande non annulable à l'état « ${row.status} »`)
      }
      const requestId = mine.esignRequestId as string
      try {
        await esign.cancelRequest(requestId)
      } catch (error) {
        // Rien n'est perdu : la demande reste en cours. Si le signataire a signé entre-temps, la relecture poursuit.
        await deps.pool.query(`update ${T} set "status" = 'signing', "updatedAt" = $2 where "id" = $1 and "status" = 'cancelling'`, [mine.id, now()])
        const message = error instanceof Error ? error.message.slice(0, 200) : 'erreur'
        await audit('onboarding.contract.cancel', 'failure', actor, mine, { requestId, error: message })
        if (error instanceof ESignError && error.code === 'CANCEL_UNSUPPORTED') throw new OnboardingError('CANCEL_UNSUPPORTED', message)
        if (error instanceof ESignError && error.code === 'NOT_CANCELLABLE') {
          const back = (await rowById(mine.id)) ?? mine
          await reconcileRow(back, actor).catch((e: unknown) => console.error('[onboarding] relecture après annulation refusée', mine.id, e instanceof Error ? e.message : e))
          throw new OnboardingError('INVALID_STATE', "demande plus annulable : déjà signée ou terminée chez le prestataire")
        }
        throw error instanceof ESignError ? new OnboardingError('ESIGN_UNAVAILABLE', message) : error
      }
      const res = await deps.pool.query<Row>(
        `update ${T} set "status" = 'draft', "esignRequestId" = null, "esignProvider" = null, "esignState" = null, "sentAt" = null,
            "contractPdf" = null, "contractSha256" = null, "templateVersion" = null,
            "signerFirstName" = null, "signerLastName" = null, "signerEmail" = null, "signerTitle" = null,
            "esignCancelCount" = coalesce("esignCancelCount", 0) + 1, "updatedAt" = $2
          where "id" = $1 and "status" = 'cancelling' returning *`,
        [mine.id, now()],
      )
      const updated = res.rows[0] ?? mine
      await audit('onboarding.contract.cancel', 'success', actor, mine, { requestId, provider: mine.esignProvider, contractSha256: mine.contractSha256, signerEmail: mine.signerEmail, cancellations: String((mine.esignCancelCount ?? 0) + 1) })
      return view(updated)
    },

    /** Onboarding de l'utilisateur, état relu chez le prestataire s'il est en cours. */
    async get(actor: OnboardingActor, id: string): Promise<OnboardingView> {
      const row = await rowOf(actor.userId, id)
      const { row: current, link } = await reconcileRow(row, actor)
      return view(current, link)
    },

    /** Callback du prestataire : désigne une demande ; l'état est relu. Rend `false` si la demande est inconnue. */
    async onProviderCallback(requestId: string): Promise<boolean> {
      if (!deps.esign) return false
      const res = await deps.pool.query<Row>(`select * from ${T} where "esignProvider" = $1 and "esignRequestId" = $2 limit 1`, [deps.esign.name, requestId])
      const row = res.rows[0]
      if (!row) return false
      await reconcileRow(row, null)
      return true
    },

    async document(actor: OnboardingActor, id: string, kind: OnboardingDocumentKind): Promise<{ filename: string; pdf: Buffer; sha256: string }> {
      const row = await rowOf(actor.userId, id)
      const [content, hash] = kind === 'contract' ? [row.contractPdf, row.contractSha256] : kind === 'signed' ? [row.signedPdf, row.signedSha256] : [row.auditPdf, row.auditSha256]
      if (!content || !hash) throw new OnboardingError('NOT_FOUND', 'document indisponible')
      return { filename: `${kind}-${row.id}.pdf`, pdf: Buffer.from(content, 'base64'), sha256: hash }
    },
  }
}

export type OnboardingService = ReturnType<typeof createOnboardingService>
