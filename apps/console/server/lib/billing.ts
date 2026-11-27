// Facturation SaaS par organisation (CDC lot 12, §10.1, §11.3) : plugin `@better-auth/stripe`.
//
// - Activée seulement si la configuration Stripe est présente (`loadBillingConfig`) : sans elle, aucune
//   route de facturation n'est montée et la console ne montre aucun écran de facturation (O3, O6).
// - On ne vend que l'hébergement : aucune fonction du produit ne dépend d'un abonnement (N6). Ce module
//   ne fournit aucune vérification « abonné ? » aux autres modules, et ne doit jamais en fournir.
// - Abonnement PAR ORGANISATION (`referenceId` = organisation). Les abonnements « utilisateur » du
//   plugin sont refusés : sans `customerType: 'organization'`, le plugin ne consulterait pas le
//   callback d'autorisation et créerait un client Stripe au nom de l'utilisateur.
// - Seul un membre ayant `billing:manage` (le propriétaire, capacité `manage_billing` des services Rust)
//   gère l'abonnement de SON organisation (C3 : jamais celle d'une autre).
// - L'organisation interne (`metadata.rmm.kind = internal`, CLI d'amorçage) n'est jamais facturée.
// - Un seul abonnement actif ou en essai par organisation (§11.3) : le plugin modifie l'abonnement
//   existant lors d'un changement d'offre ; un index unique partiel le garantit aussi en base
//   (`ensureBillingConstraints`), même face à un abonnement créé à la main dans Stripe.
// - Webhook vérifié par signature (plugin) et idempotent : chaque événement Stripe est RÉSERVÉ par son
//   identifiant avant traitement et marqué TRAITÉ seulement après (`processedAt`). Un événement déjà
//   traité est neutralisé (aucun effet, aucun audit) ; un événement dont le traitement a échoué (ou dont
//   le processus est tombé) est retraité à sa relivraison, une fois la réservation échue.
// - Chaque événement de facturation est audité (S8) : actions des membres (crochet `after` de
//   auth.ts, `describeAuthAction`) et événements reçus de Stripe (callbacks ci-dessous).

import { stripe as stripePlugin, type StripePlan, type Subscription } from '@better-auth/stripe'
import type { BetterAuthPlugin } from 'better-auth'
import { APIError, createAuthEndpoint, createAuthMiddleware, getSessionFromCtx, sessionMiddleware } from 'better-auth/api'
import type { Pool } from 'pg'
import Stripe from 'stripe'

import { can } from '../../shared/access'
import type { AuditSink } from './audit'
import type { BillingConfig, BillingPlan } from './config'

/** Ce dont la facturation a besoin à l'exécution : le client Stripe est injecté (simulé en test). */
export interface BillingRuntime {
  stripeClient: Stripe
  webhookSecret: string
  plans: BillingPlan[]
}

/** Type donné aux événements Stripe déjà traités : aucun gestionnaire du plugin ne le reconnaît. */
export const DUPLICATE_EVENT_TYPE = 'rmm.duplicate_event'

/** Chemins du plugin qui portent une organisation (`/subscription/success` est une redirection). */
const ORGANIZATION_SCOPED_PATHS = new Set([
  '/subscription/upgrade',
  '/subscription/cancel',
  '/subscription/restore',
  '/subscription/list',
  '/subscription/billing-portal',
])

/** Client Stripe réel (serveur Nitro, CLI) ; les tests passent un client simulé. */
export function createBillingRuntime(config: BillingConfig | null): BillingRuntime | null {
  if (!config) return null
  return {
    // Aucun appel réseau à la construction : le client ne contacte Stripe qu'à la première requête.
    stripeClient: new Stripe(config.stripeSecretKey, { appInfo: { name: 'rmm-console' } }),
    webhookSecret: config.stripeWebhookSecret,
    plans: config.plans,
  }
}

interface OrganizationRow {
  id: string
  internal: boolean
}

/** Organisation interne : `metadata.rmm.kind = internal` ou `metadata.rmm.billing = free`. */
export function isInternalOrganization(metadata: unknown): boolean {
  let parsed: unknown = metadata
  if (typeof metadata === 'string') {
    if (!metadata) return false
    try {
      parsed = JSON.parse(metadata)
    } catch {
      return false
    }
  }
  const rmm = parsed && typeof parsed === 'object' ? (parsed as { rmm?: { kind?: unknown; billing?: unknown } }).rmm : undefined
  return rmm?.kind === 'internal' || rmm?.billing === 'free'
}

async function findOrganization(pool: Pool, organizationId: string): Promise<OrganizationRow | null> {
  const res = await pool.query<{ id: string; metadata: string | null }>(`select "id", "metadata" from "organization" where "id" = $1 limit 1`, [organizationId])
  const row = res.rows[0]
  return row ? { id: row.id, internal: isInternalOrganization(row.metadata) } : null
}

async function memberRole(pool: Pool, userId: string, organizationId: string): Promise<string | null> {
  const res = await pool.query<{ role: string }>(`select "role" from "member" where "userId" = $1 and "organizationId" = $2 limit 1`, [userId, organizationId])
  return res.rows[0]?.role ?? null
}

/**
 * Callback d'autorisation du plugin (§11.3) : l'utilisateur gère-t-il la facturation de CETTE
 * organisation ? Il faut en être membre avec `billing:manage`. Jamais de souscription pour
 * l'organisation interne.
 */
export async function authorizeBillingReference(pool: Pool, userId: string, organizationId: string, action: string): Promise<boolean> {
  const org = await findOrganization(pool, organizationId)
  if (!org) return false
  if (org.internal && action === 'upgrade-subscription') return false
  return can(await memberRole(pool, userId, organizationId), 'billing', 'manage')
}

/** Durée d'une réservation d'événement : au-delà, un événement réservé mais non traité est repris. */
export const STRIPE_EVENT_LEASE_SECONDS = 300

export type StripeEventClaim = 'claimed' | 'processed' | 'in-flight'

/**
 * Réserve l'événement Stripe pour le traiter. `claimed` : à traiter (première livraison, ou réservation
 * précédente échue sans traitement) ; `processed` : déjà traité (rejeu) ; `in-flight` : une autre
 * livraison le traite en ce moment. La réservation est atomique (une seule livraison l'obtient).
 */
export async function claimStripeEvent(pool: Pool, event: { id: string; type: string }, leaseSeconds = STRIPE_EVENT_LEASE_SECONDS): Promise<StripeEventClaim> {
  const claimed = await pool.query(
    `insert into "billingEvent" ("id", "type", "receivedAt") values ($1, $2, now())
     on conflict ("id") do update set "receivedAt" = now()
       where "billingEvent"."processedAt" is null and "billingEvent"."receivedAt" < now() - make_interval(secs => $3)
     returning "id"`,
    [event.id, event.type, leaseSeconds],
  )
  if ((claimed.rowCount ?? 0) > 0) return 'claimed'
  const state = await pool.query<{ processed: boolean }>(`select "processedAt" is not null as "processed" from "billingEvent" where "id" = $1`, [event.id])
  return state.rows[0]?.processed ? 'processed' : 'in-flight'
}

/** Marque l'événement traité : ses relivraisons seront neutralisées. */
export async function markStripeEventProcessed(pool: Pool, eventId: string): Promise<void> {
  await pool.query(`update "billingEvent" set "processedAt" = now() where "id" = $1`, [eventId])
}

/** Livraison refusée parce qu'une autre traite le même événement : Stripe la relivrera plus tard. */
export class StripeEventInFlightError extends Error {
  override name = 'StripeEventInFlightError'
}

/**
 * Client Stripe dont la vérification des webhooks déduplique les événements : la signature est vérifiée
 * par le SDK Stripe (inchangé), puis l'événement est réservé. Déjà traité : rendu inoffensif (type
 * inconnu du plugin, réponse 200 pour que Stripe cesse de le livrer). En cours ailleurs : refusé (400,
 * Stripe relivrera). Le marquage « traité » se fait dans `onEvent`, après les gestionnaires du plugin.
 */
export function withEventDeduplication(client: Stripe, pool: Pool): Stripe {
  const webhooks = client.webhooks
  const guarded = new Proxy(webhooks, {
    get(target, prop, receiver) {
      if (prop === 'constructEventAsync') {
        return async (...args: Parameters<typeof webhooks.constructEventAsync>) => {
          const event = await target.constructEventAsync(...args)
          const claim = await claimStripeEvent(pool, event)
          if (claim === 'claimed') return event
          if (claim === 'in-flight') throw new StripeEventInFlightError(`événement Stripe ${event.id} en cours de traitement`)
          return { ...event, type: DUPLICATE_EVENT_TYPE } as unknown as Stripe.Event
        }
      }
      if (prop === 'constructEvent') {
        // Le plugin préfère la version asynchrone ; la synchrone ne pourrait pas consulter la base.
        return undefined
      }
      return Reflect.get(target, prop, receiver)
    },
  })
  return new Proxy(client, {
    get(target, prop, receiver) {
      if (prop === 'webhooks') return guarded
      return Reflect.get(target, prop, receiver)
    },
  })
}

function toPluginPlan(plan: BillingPlan): StripePlan {
  return {
    name: plan.name,
    priceId: plan.priceId,
    ...(plan.seatPriceId ? { seatPriceId: plan.seatPriceId } : {}),
    ...(plan.annualPriceId ? { annualDiscountPriceId: plan.annualPriceId } : {}),
    ...(plan.trialDays ? { freeTrial: { days: plan.trialDays } } : {}),
  }
}

function forbidden(code: string, message: string): APIError {
  return new APIError('FORBIDDEN', { code, message })
}

/** Abonnement courant d'une organisation : l'actif ou en essai, sinon le plus récent. */
async function currentSubscription(pool: Pool, organizationId: string) {
  const res = await pool.query<{
    plan: string
    status: string
    seats: number | null
    periodStart: Date | null
    periodEnd: Date | null
    trialEnd: Date | null
    cancelAtPeriodEnd: boolean | null
    cancelAt: Date | null
    billingInterval: string | null
  }>(
    `select "plan", "status", "seats", "periodStart", "periodEnd", "trialEnd", "cancelAtPeriodEnd", "cancelAt", "billingInterval"
       from "subscription" where "referenceId" = $1
      order by ("status" in ('active', 'trialing')) desc, "periodEnd" desc nulls last
      limit 1`,
    [organizationId],
  )
  return res.rows[0] ?? null
}

export interface BillingPluginDeps {
  billing: BillingRuntime
  pool: Pool
  audit: AuditSink
}

/** Plugins de la facturation (Stripe + règles du produit), montés seulement si Stripe est configuré. */
export function billingPlugins(deps: BillingPluginDeps) {
  const { billing, pool, audit } = deps

  async function auditStripeEvent(action: string, event: Stripe.Event, subscription: Subscription | null | undefined) {
    if (!subscription) return
    try {
      await audit.record({
        occurredAt: new Date().toISOString(),
        action,
        result: 'success',
        actor: { userId: null, email: null, kind: 'system', system: 'stripe' },
        organizationId: subscription.referenceId,
        target: { type: 'subscription', id: subscription.id },
        ip: null,
        details: {
          plan: subscription.plan ?? null,
          status: subscription.status ?? null,
          seats: subscription.seats === undefined || subscription.seats === null ? null : String(subscription.seats),
          stripeEvent: event.id,
          stripeEventType: event.type,
        },
      })
    } catch (error) {
      console.error('[audit] écriture impossible', action, error)
    }
  }

  const stripe = stripePlugin({
    stripeClient: withEventDeduplication(billing.stripeClient, pool),
    stripeWebhookSecret: billing.webhookSecret,
    // Appelé après le gestionnaire de l'événement (le plugin n'y arrive pas si le traitement lève) :
    // l'événement n'est marqué traité qu'ici. Un échec du marquage fait répondre 400 : Stripe relivre.
    onEvent: async (event) => {
      if ((event.type as string) === DUPLICATE_EVENT_TYPE) return
      await markStripeEventProcessed(pool, event.id)
    },
    // Pas de client Stripe par utilisateur : seules les organisations sont facturées.
    createCustomerOnSignUp: false,
    organization: {
      enabled: true,
      getCustomerCreateParams: async (organization) => ({ metadata: { rmmOrganizationSlug: organization.slug } }),
    },
    subscription: {
      enabled: true,
      plans: billing.plans.map(toPluginPlan),
      authorizeReference: async ({ user, referenceId, action }) => authorizeBillingReference(pool, user.id, referenceId, action),
      onSubscriptionComplete: async ({ event, subscription }) => auditStripeEvent('billing.subscription.complete', event, subscription),
      onSubscriptionCreated: async ({ event, subscription }) => auditStripeEvent('billing.subscription.created', event, subscription),
      onSubscriptionUpdate: async ({ event, subscription }) => auditStripeEvent('billing.subscription.updated', event, subscription),
      onSubscriptionCancel: async ({ event, subscription }) => auditStripeEvent('billing.subscription.cancel-scheduled', event, subscription),
      onSubscriptionDeleted: async ({ event, subscription }) => auditStripeEvent('billing.subscription.deleted', event, subscription),
    },
  })

  const rules = {
    id: 'rmm-billing',
    hooks: {
      before: [
        {
          matcher: (ctx: { path?: string }) => ORGANIZATION_SCOPED_PATHS.has(ctx.path ?? ''),
          handler: createAuthMiddleware(async (ctx) => {
            const input = { ...((ctx.query ?? {}) as Record<string, unknown>), ...((ctx.body ?? {}) as Record<string, unknown>) }
            if (input.customerType !== 'organization') {
              throw new APIError('BAD_REQUEST', { code: 'BILLING_REQUIRES_ORGANIZATION', message: 'Billing is per organization: customerType must be "organization"' })
            }
            if (ctx.path !== '/subscription/upgrade') return
            const session = await getSessionFromCtx(ctx)
            if (!session) return
            const referenceId = typeof input.referenceId === 'string' ? input.referenceId : (session.session as { activeOrganizationId?: string | null }).activeOrganizationId
            if (!referenceId) return
            // Seul un membre apprend que l'organisation est interne ; les autres reçoivent le refus du plugin.
            const org = await findOrganization(pool, referenceId)
            if (org?.internal && (await memberRole(pool, session.user.id, referenceId))) {
              throw forbidden('INTERNAL_ORGANIZATION_NOT_BILLABLE', 'The internal organization is never billed')
            }
          }),
        },
      ],
    },
    schema: {
      billingEvent: {
        fields: {
          type: { type: 'string', required: true },
          // Réservation (première livraison, ou reprise après échéance) ; `processedAt` : traité.
          receivedAt: { type: 'date', required: true },
          processedAt: { type: 'date', required: false },
        },
      },
    },
    endpoints: {
      // Écran « Facturation » : offres, abonnement courant et sièges de l'organisation. Réservé à
      // `billing:manage` ; un non-membre reçoit le même refus qu'un membre sans le droit (C3).
      billingOverview: createAuthEndpoint('/billing/overview', { method: 'GET', use: [sessionMiddleware] }, async (ctx) => {
        const session = ctx.context.session
        const query = (ctx.query ?? {}) as Record<string, unknown>
        const organizationId = typeof query.organizationId === 'string' && query.organizationId ? query.organizationId : (session.session as { activeOrganizationId?: string | null }).activeOrganizationId
        if (!organizationId) throw new APIError('BAD_REQUEST', { code: 'ORGANIZATION_REFERENCE_ID_REQUIRED', message: 'No organization' })
        const org = await findOrganization(pool, organizationId)
        if (!org || !can(await memberRole(pool, session.user.id, organizationId), 'billing', 'manage')) {
          throw forbidden('BILLING_FORBIDDEN', 'Billing is managed by the organization owner')
        }
        const members = await pool.query<{ n: number }>(`select count(*)::int as n from "member" where "organizationId" = $1`, [organizationId])
        const subscription = org.internal ? null : await currentSubscription(pool, organizationId)
        const plans = billing.plans.map((p) => ({ name: p.name, label: p.label ?? p.name, perSeat: !!p.seatPriceId, annual: !!p.annualPriceId, trialDays: p.trialDays ?? null }))
        return ctx.json({
          organizationId,
          internal: org.internal,
          memberCount: members.rows[0]?.n ?? 0,
          plans: org.internal ? [] : plans,
          subscription: subscription
            ? {
                ...subscription,
                label: plans.find((p) => p.name === subscription.plan)?.label ?? subscription.plan,
                perSeat: plans.find((p) => p.name === subscription.plan)?.perSeat ?? false,
              }
            : null,
        })
      }),
    },
  } satisfies BetterAuthPlugin

  return [stripe, rules] as const
}

/**
 * Schéma de la facturation, créé par la migration QUELLE QUE SOIT la configuration : activer Stripe
 * plus tard ne demande aucune migration particulière. Aucune route n'est montée par ce plugin.
 */
export function billingSchemaPlugin(): BetterAuthPlugin {
  const schemaOnly = stripePlugin({
    // Jamais appelé : seul le schéma du plugin est lu.
    stripeClient: {} as Stripe,
    stripeWebhookSecret: 'schema-only',
    organization: { enabled: true },
    subscription: { enabled: true, plans: [] },
  })
  return {
    id: 'rmm-billing-schema',
    schema: {
      ...schemaOnly.schema,
      billingEvent: {
        fields: {
          type: { type: 'string', required: true },
          // Réservation (première livraison, ou reprise après échéance) ; `processedAt` : traité.
          receivedAt: { type: 'date', required: true },
          processedAt: { type: 'date', required: false },
        },
      },
    },
  }
}

/**
 * Contraintes posées après la migration de Better Auth : un seul abonnement actif ou en essai par
 * organisation (§11.3). Idempotent.
 */
export async function ensureBillingConstraints(pool: Pool): Promise<void> {
  await pool.query(
    `create unique index if not exists "subscription_one_active_per_reference"
       on "subscription" ("referenceId") where "status" in ('active', 'trialing')`,
  )
}
