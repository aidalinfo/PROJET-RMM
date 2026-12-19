// Facturation SaaS par organisation (CDC lot 12, §10.1, §11.3) : plugin `@better-auth/stripe`.
//
// - Activée seulement si la configuration Stripe est présente (`loadBillingConfig`) : sans elle, aucune
//   route de facturation n'est montée et la console ne montre aucun écran de facturation (O3, O6).
// - Logiciel libre auto-hébergé ; hébergement et prestations de support éventuels selon l'offre et la commande (décision mise à jour par Killian le 19/12/2026, canal Palmi) : aucune fonction du produit ne dépend d'un abonnement (N6). Ce module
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
// - Les gestionnaires du plugin (`checkout.session.completed`, `customer.subscription.*`) AVALENT leurs
//   erreurs (journal `error`, puis réponse 200) : `onEvent`, appelé après eux, ne prouve donc pas le
//   succès. L'événement est marqué traité dans les callbacks de succès (`onSubscription*`, appelés
//   seulement après l'écriture en base) ; à défaut, `onEvent` tranche avec ce que le plugin a
//   journalisé pendant CETTE livraison (`runInWebhookScope`, `noteAuthLog`) :
//     · une erreur → échec : réponse 400, événement non marqué, Stripe relivre ;
//       sauf le second abonnement actif refusé par l'index unique (§11.3) : refus voulu, audité, marqué ;
//     · aucune erreur → événement sans effet (offre inconnue, client inconnu, abonnement déjà connu…) :
//       audité (`billing.webhook.ignored`, avec le motif journalisé par le plugin) et marqué traité.
//       Décision : le relivrer ne changerait rien (même charge utile, même configuration) ; la trace
//       d'audit suffit à corriger la configuration puis à resynchroniser depuis le tableau de bord Stripe.
// - Chaque événement de facturation est audité (S8) : actions des membres (crochet `after` de
//   auth.ts, `describeAuthAction`) et événements reçus de Stripe (callbacks ci-dessous).

import { AsyncLocalStorage } from 'node:async_hooks'

import { stripe as stripePlugin, type StripePlan, type Subscription } from '@better-auth/stripe'
import type { BetterAuthPlugin } from 'better-auth'
import { APIError, createAuthEndpoint, createAuthMiddleware, getSessionFromCtx, isAPIError, sessionMiddleware } from 'better-auth/api'
import type { Pool } from 'pg'
import Stripe from 'stripe'

import { can } from '../../shared/access'
import { isPortalConfigurationMessage, PORTAL_CONFIGURATION_ERROR } from '../../shared/billing'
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

/** Champs d'une requête de facturation que le plugin lit dans le corps OU dans la chaîne de requête. */
const BILLING_REFERENCE_FIELDS = ['referenceId', 'customerType'] as const

/**
 * Lit `referenceId` et `customerType` d'une requête de facturation EXACTEMENT comme le plugin Stripe
 * (`body.x || query.x`), ou refuse la requête (issue #100). Le plugin laisse une chaîne vide du corps
 * céder la place à la chaîne de requête : une garde qui fusionne autrement (`{ ...query, ...body }`)
 * verrait une autre organisation que celle sur laquelle le plugin agit. Sont donc refusées : une valeur
 * vide ou qui n'est pas une chaîne, et une valeur présente à la fois dans le corps et dans la chaîne de
 * requête avec deux valeurs différentes. Ce qui passe se lit sans ambiguïté.
 */
export function billingReference(body: unknown, query: unknown): { referenceId: string | null; customerType: string | null } {
  const sources = [body, query].map((s) => (s && typeof s === 'object' ? (s as Record<string, unknown>) : {}))
  const out: Record<string, string | null> = {}
  for (const field of BILLING_REFERENCE_FIELDS) {
    const values = sources.filter((s) => s[field] !== undefined).map((s) => s[field])
    if (values.some((v) => typeof v !== 'string' || v.length === 0) || new Set(values).size > 1) {
      throw new APIError('BAD_REQUEST', { code: 'BILLING_REFERENCE_AMBIGUOUS', message: `${field} must be a non-empty string, given once (body or query)` })
    }
    out[field] = (values[0] as string | undefined) ?? null
  }
  return { referenceId: out.referenceId ?? null, customerType: out.customerType ?? null }
}

/** Le chemin est-il une route de facturation d'une organisation (plugin Stripe) ? */
export function isOrganizationBillingPath(path: string | undefined): boolean {
  return ORGANIZATION_SCOPED_PATHS.has(path ?? '')
}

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

/** Partie `rmm` des métadonnées d'une organisation (objet ou JSON stocké), `undefined` si absente ou illisible. */
function rmmMetadataOf(metadata: unknown): unknown {
  let parsed: unknown = metadata
  if (typeof metadata === 'string') {
    if (!metadata) return undefined
    try {
      parsed = JSON.parse(metadata)
    } catch {
      return undefined
    }
  }
  return parsed && typeof parsed === 'object' ? (parsed as { rmm?: unknown }).rmm : undefined
}

/** Forme canonique (clés triées) d'une valeur JSON, pour comparer deux marqueurs. */
function canonicalJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(',')}]`
  if (value && typeof value === 'object') {
    const entries = Object.entries(value as Record<string, unknown>).filter(([, v]) => v !== undefined)
    return `{${entries.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([k, v]) => `${JSON.stringify(k)}:${canonicalJson(v)}`).join(',')}}`
  }
  return JSON.stringify(value ?? null)
}

/**
 * Les deux métadonnées portent-elles le même marqueur `rmm` (organisation interne ou cliente) ? Le
 * marqueur est posé par la CLI d'amorçage et ne change jamais par l'API (issue #25).
 */
export function sameRmmMarker(current: unknown, next: unknown): boolean {
  return canonicalJson(rmmMetadataOf(current)) === canonicalJson(rmmMetadataOf(next))
}

/** Organisation interne : `metadata.rmm.kind = internal` ou `metadata.rmm.billing = free`. */
export function isInternalOrganization(metadata: unknown): boolean {
  const rmm = rmmMetadataOf(metadata) as { kind?: unknown; billing?: unknown } | undefined
  return !!rmm && typeof rmm === 'object' && (rmm.kind === 'internal' || rmm.billing === 'free')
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

/** Traitement d'un événement en échec (erreur avalée par le plugin) : 400, Stripe relivrera. */
export class StripeEventFailedError extends Error {
  override name = 'StripeEventFailedError'
}

/** Types d'événements traités par un gestionnaire du plugin (qui avale ses erreurs). */
const PLUGIN_HANDLED_EVENTS = new Set(['checkout.session.completed', 'customer.subscription.created', 'customer.subscription.updated', 'customer.subscription.deleted'])

/** Ce qui s'est passé pendant UNE requête traitée par Better Auth (portée asynchrone). */
interface RequestScope {
  /** Événements Stripe dont un callback de succès a marqué le traitement. */
  completed: Set<string>
  /** Messages `error` journalisés par Better Auth pendant la requête. */
  errors: string[]
  /** Messages `warn` et `info` : motif d'un événement sans effet. */
  notes: string[]
}

const requestScope = new AsyncLocalStorage<RequestScope>()

/**
 * Exécute une requête Better Auth dans sa propre portée : `onEvent` y lit ce que le plugin Stripe a
 * journalisé pendant CETTE livraison (sans confusion avec une livraison concurrente).
 */
export function runInWebhookScope<T>(fn: () => T): T {
  return requestScope.run({ completed: new Set(), errors: [], notes: [] }, fn)
}

/** Journal de Better Auth (option `logger.log`) : note l'entrée dans la portée de la requête. */
export function noteAuthLog(level: string, message: string): void {
  const scope = requestScope.getStore()
  if (!scope) return
  if (level === 'error') scope.errors.push(message)
  else if (level === 'warn' || level === 'info') scope.notes.push(message)
}

/** Motif court et sans secret (identifiants Stripe seulement) pour l'audit. */
function reasonOf(messages: string[]): string | null {
  const last = messages.at(-1)
  return last ? last.slice(0, 300) : null
}

/**
 * Client Stripe dont la vérification des webhooks déduplique les événements : la signature est vérifiée
 * par le SDK Stripe (inchangé), puis l'événement est réservé. Déjà traité : rendu inoffensif (type
 * inconnu du plugin, réponse 200 pour que Stripe cesse de le livrer). En cours ailleurs : refusé (400,
 * Stripe relivrera). Le marquage « traité » se fait après le traitement réussi (voir `billingPlugins`).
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

/**
 * Code de l'échec « offre changée chez Stripe, écriture en base impossible » (issue #26) : l'audit
 * (`details.error`) dit ainsi que Stripe a été modifié.
 */
export const SUBSCRIPTION_RECORD_FAILED = 'SUBSCRIPTION_UPDATED_AT_STRIPE_NOT_RECORDED'

function forbidden(code: string, message: string): APIError {
  return new APIError('FORBIDDEN', { code, message })
}

/**
 * Échec d'une requête de facturation (réponse d'erreur du plugin, ou de Stripe relayée par lui) :
 * - un refus de Stripe dû à la configuration du portail client reçoit le code
 *   `STRIPE_PORTAL_CONFIGURATION` (Stripe n'en donne pas), traduit par l'écran et repris par l'audit ;
 * - un refus venu de Stripe (sans code de la console, en majuscules) est journalisé avec son message,
 *   qui ne contient que des identifiants Stripe, jamais de secret.
 * Le corps de l'erreur est complété sur place : la réponse et l'audit portent le même code.
 */
export function noteBillingFailure(path: string | undefined, returned: unknown): void {
  if (!ORGANIZATION_SCOPED_PATHS.has(path ?? '') || !isAPIError(returned)) return
  const body = returned.body as { code?: unknown; message?: unknown } | undefined
  if (!body) return
  const code = typeof body.code === 'string' && body.code ? body.code : null
  const fromStripe = !code || !/^[A-Z0-9_]+$/.test(code)
  if (!fromStripe) return
  if (isPortalConfigurationMessage(body.message)) body.code = PORTAL_CONFIGURATION_ERROR
  const message = typeof body.message === 'string' ? body.message.slice(0, 500) : null
  console.error(JSON.stringify({ billing: { requestFailed: true, path, status: returned.statusCode, stripeCode: code, code: body.code ?? null, message } }))
  // Le message de Stripe reste dans le journal du serveur, jamais dans la réponse (issue #27) : il peut
  // décrire la clé de l'hébergeur (« Invalid API Key provided: sk_live_… », clé restreinte sans droit).
  // L'écran ne s'appuie que sur le code.
  body.message = STRIPE_FAILURE_MESSAGE
}

/** Message unique rendu au navigateur pour un refus de Stripe (le détail est journalisé). */
export const STRIPE_FAILURE_MESSAGE = 'Stripe request failed'

/**
 * Erreur de l'API Stripe sur le chemin propre à la console : journalisée avec le message de Stripe,
 * rendue au client avec un message générique et le seul code de Stripe (issue #27).
 */
function stripeFailure(path: string | undefined, error: unknown): APIError {
  const { message, code, type } = (error ?? {}) as { message?: unknown; code?: unknown; type?: unknown }
  console.error(
    JSON.stringify({
      billing: { requestFailed: true, path, stripeType: typeof type === 'string' ? type : null, stripeCode: typeof code === 'string' ? code : null, message: typeof message === 'string' ? message.slice(0, 500) : null },
    }),
  )
  return new APIError('BAD_REQUEST', { message: STRIPE_FAILURE_MESSAGE, ...(typeof code === 'string' ? { code } : {}) })
}

/** Chemin de retour dans la console (jamais une autre origine). */
function consolePath(value: unknown): string {
  return typeof value === 'string' && value.startsWith('/') && !value.startsWith('//') ? value : '/'
}

/** Une offre facturée uniquement au siège : un seul prix, quantité = membres. */
function seatOnly(plan: BillingPlan): boolean {
  return !!plan.seatPriceId && plan.seatPriceId === plan.priceId
}

/** Lignes d'abonnement d'une offre : prix de base (quantité 1) et prix au siège (quantité = membres). */
export function planLineItems(plan: BillingPlan, memberCount: number, annual: boolean): { role: 'base' | 'seat'; price: string; quantity: number }[] {
  const items: { role: 'base' | 'seat'; price: string; quantity: number }[] = []
  if (!seatOnly(plan)) items.push({ role: 'base', price: annual && plan.annualPriceId ? plan.annualPriceId : plan.priceId, quantity: 1 })
  if (plan.seatPriceId) items.push({ role: 'seat', price: plan.seatPriceId, quantity: Math.max(memberCount, 1) })
  return items
}

type StripeItemUpdate = { id: string; price: string; quantity: number } | { id: string; deleted: true } | { price: string; quantity: number }

/**
 * Modifications des lignes d'un abonnement Stripe pour passer de `oldPlan` à `target` : chaque ligne de
 * l'ancienne offre est remplacée par la ligne de même rôle (base, siège) de la nouvelle, ou supprimée ;
 * les lignes manquantes sont ajoutées. Les lignes étrangères aux deux offres ne sont pas touchées
 * (sauf offre précédente inconnue : toutes ses lignes sont remplacées).
 */
export function planChangeItems(
  current: { id: string; price: string }[],
  oldPlan: BillingPlan | undefined,
  target: BillingPlan,
  memberCount: number,
  annual: boolean,
): StripeItemUpdate[] {
  const roleOf = (price: string): 'base' | 'seat' | null => {
    if (!oldPlan) return 'base'
    if (price === oldPlan.seatPriceId) return 'seat'
    if (price === oldPlan.priceId || price === oldPlan.annualPriceId) return 'base'
    return null
  }
  const pending = planLineItems(target, memberCount, annual)
  const take = (role: 'base' | 'seat') => {
    const i = pending.findIndex((p) => p.role === role)
    return pending.splice(i >= 0 ? i : 0, 1)[0]
  }
  const updates: StripeItemUpdate[] = []
  for (const item of current) {
    const role = roleOf(item.price)
    if (!role) continue
    const next = take(role)
    updates.push(next ? { id: item.id, price: next.price, quantity: next.quantity } : { id: item.id, deleted: true })
  }
  for (const rest of pending) updates.push({ price: rest.price, quantity: rest.quantity })
  return updates
}

async function countMembers(pool: Pool, organizationId: string): Promise<number> {
  const res = await pool.query<{ n: number }>(`select count(*)::int as n from "member" where "organizationId" = $1`, [organizationId])
  return res.rows[0]?.n ?? 0
}

/** Abonnement en cours (actif ou en essai) d'une organisation, s'il est déjà lié à Stripe. */
async function liveSubscription(pool: Pool, organizationId: string) {
  const res = await pool.query<{ id: string; plan: string; stripeSubscriptionId: string }>(
    `select "id", "plan", "stripeSubscriptionId" from "subscription"
      where "referenceId" = $1 and "status" in ('active', 'trialing') and "stripeSubscriptionId" is not null
      limit 1`,
    [organizationId],
  )
  return res.rows[0] ?? null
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
  /**
   * Audit d'une action d'un membre (auth.ts, `recordAudit`) : ce que le crochet `before` de ce plugin
   * refuse ou traite lui-même ne passe pas par le crochet `after` de Better Auth (court-circuit).
   */
  recordAudit?: (ctx: unknown, returned: unknown) => Promise<void>
}

/** Plugins de la facturation (Stripe + règles du produit), montés seulement si Stripe est configuré. */
export function billingPlugins(deps: BillingPluginDeps) {
  const { billing, pool, audit } = deps
  const recordAudit = deps.recordAudit ?? (async () => {})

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

  /** Événement reçu sans effet ou refusé : tracé dans le journal de l'instance (ou de l'organisation). */
  async function auditWebhookOutcome(action: string, result: 'success' | 'failure', event: Stripe.Event, organizationId: string | null, reason: string | null) {
    try {
      await audit.record({
        occurredAt: new Date().toISOString(),
        action,
        result,
        actor: { userId: null, email: null, kind: 'system', system: 'stripe' },
        organizationId,
        target: { type: 'stripe-event', id: event.id },
        ip: null,
        details: { stripeEvent: event.id, stripeEventType: event.type, reason },
      })
    } catch (error) {
      console.error('[audit] écriture impossible', action, error)
    }
  }

  /** Callback de succès du plugin (appelé après l'écriture en base) : audit, puis événement traité. */
  async function completed(action: string, event: Stripe.Event, subscription: Subscription | null | undefined) {
    await auditStripeEvent(action, event, subscription)
    // Un échec ici lève dans le gestionnaire du plugin, qui le journalise : `onEvent` répond 400.
    await markStripeEventProcessed(pool, event.id)
    requestScope.getStore()?.completed.add(event.id)
  }

  /**
   * Création refusée par l'index « un seul abonnement actif ou en essai par organisation » (§11.3) :
   * un second abonnement actif créé hors de la console (tableau de bord Stripe). Rend l'organisation.
   */
  async function refusedSecondSubscription(event: Stripe.Event): Promise<string | null> {
    if (event.type !== 'customer.subscription.created') return null
    const sub = event.data.object as Stripe.Subscription
    if (sub.status !== 'active' && sub.status !== 'trialing') return null
    const customer = typeof sub.customer === 'string' ? sub.customer : sub.customer?.id
    if (!customer) return null
    const res = await pool.query<{ referenceId: string }>(
      `select s."referenceId" from "subscription" s join "organization" o on o."id" = s."referenceId"
        where o."stripeCustomerId" = $1 and s."status" in ('active', 'trialing')
          and s."stripeSubscriptionId" is distinct from $2
        limit 1`,
      [customer, sub.id],
    )
    return res.rows[0]?.referenceId ?? null
  }

  const stripe = stripePlugin({
    stripeClient: withEventDeduplication(billing.stripeClient, pool),
    stripeWebhookSecret: billing.webhookSecret,
    // Appelé après le gestionnaire de l'événement, QUE CELUI-CI AIT RÉUSSI OU NON (il avale ses
    // erreurs). Toute exception levée ici fait répondre 400 : l'événement reste non traité, Stripe
    // relivre. Voir l'en-tête du fichier pour la décision sur les événements sans effet.
    onEvent: async (event) => {
      const type = event.type as string
      if (type === DUPLICATE_EVENT_TYPE) return
      // Types sans gestionnaire dans le plugin : rien n'a pu échouer avant nous.
      if (!PLUGIN_HANDLED_EVENTS.has(type)) {
        await markStripeEventProcessed(pool, event.id)
        return
      }
      const scope = requestScope.getStore()
      // Sans portée, impossible de distinguer un échec d'un événement sans effet : on refuse (400)
      // plutôt que de marquer traité un événement peut-être perdu.
      if (!scope) throw new StripeEventFailedError(`événement Stripe ${event.id} reçu hors de runInWebhookScope`)
      if (scope.completed.has(event.id)) return
      if (scope.errors.length > 0) {
        const organizationId = await refusedSecondSubscription(event)
        if (organizationId) {
          await auditWebhookOutcome('billing.webhook.refused', 'failure', event, organizationId, 'second active subscription refused (one active subscription per organization)')
          await markStripeEventProcessed(pool, event.id)
          return
        }
        console.error(JSON.stringify({ billing: { webhookFailed: true, stripeEvent: event.id, stripeEventType: type, reason: reasonOf(scope.errors) } }))
        throw new StripeEventFailedError(`événement Stripe ${event.id} : traitement en échec, relivraison attendue`)
      }
      await auditWebhookOutcome('billing.webhook.ignored', 'success', event, null, reasonOf(scope.notes) ?? 'no effect')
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
      // Appelés par le plugin seulement après l'écriture réussie en base : c'est là que l'événement
      // devient « traité ».
      onSubscriptionComplete: async ({ event, subscription }) => completed('billing.subscription.complete', event, subscription),
      onSubscriptionCreated: async ({ event, subscription }) => completed('billing.subscription.created', event, subscription),
      onSubscriptionUpdate: async ({ event, subscription }) => completed('billing.subscription.updated', event, subscription),
      onSubscriptionCancel: async ({ event, subscription }) => completed('billing.subscription.cancel-scheduled', event, subscription),
      onSubscriptionDeleted: async ({ event, subscription }) => completed('billing.subscription.deleted', event, subscription),
    },
  })

  // Contexte d'un crochet (celui que reçoit `getSessionFromCtx`).
  type MiddlewareCtx = Parameters<typeof getSessionFromCtx>[0]

  /**
   * Règles des requêtes de facturation d'une organisation (crochet `before`). Pour
   * `/subscription/upgrade` :
   * - les sièges ne sont JAMAIS choisis par le client : la quantité est imposée (membres de
   *   l'organisation pour une offre au siège, 1 sinon) ;
   * - un changement d'offre qui fait entrer ou sortir le prix au siège est fait ici, directement sur
   *   l'abonnement Stripe : le plugin le confierait au portail client (`subscription_update_confirm`),
   *   qui ne porte qu'une ligne, sans quantité de sièges (recette : offre au siège facturée 1 siège).
   *   La réponse est celle du plugin (`url` de retour, `redirect`), et l'action est auditée ici.
   */
  async function organizationScoped(ctx: MiddlewareCtx) {
    const body = (ctx.body ?? {}) as Record<string, unknown>
    // Offre, sièges, retour… : le plugin ne les lit que dans le corps (schéma de `/subscription/upgrade`).
    const input = body
    // Même lecture que le plugin, ou refus (issue #100) : jamais une autre organisation que la sienne.
    const reference = billingReference(ctx.body, ctx.query)
    if (reference.customerType !== 'organization') {
      throw new APIError('BAD_REQUEST', { code: 'BILLING_REQUIRES_ORGANIZATION', message: 'Billing is per organization: customerType must be "organization"' })
    }
    if (ctx.path !== '/subscription/upgrade') return
    const session = await getSessionFromCtx(ctx)
    if (!session) return
    const referenceId = reference.referenceId ?? (session.session as { activeOrganizationId?: string | null }).activeOrganizationId
    if (!referenceId) return
    // Seul un membre apprend que l'organisation est interne ; les autres reçoivent le refus du plugin.
    const org = await findOrganization(pool, referenceId)
    if (org?.internal && (await memberRole(pool, session.user.id, referenceId))) {
      throw forbidden('INTERNAL_ORGANIZATION_NOT_BILLABLE', 'The internal organization is never billed')
    }
    const target = billing.plans.find((p) => p.name === input.plan)
    // Offre inconnue : le plugin répond `SUBSCRIPTION_PLAN_NOT_FOUND`.
    if (!target) return
    const memberCount = await countMembers(pool, referenceId)
    const current = await liveSubscription(pool, referenceId)
    const oldPlan = current ? billing.plans.find((p) => p.name === current.plan) : undefined
    if (current && current.plan !== target.name && (target.seatPriceId || oldPlan?.seatPriceId)) {
      // Mêmes contrôles que le plugin (`authorizeReference`), qui n'est pas appelé sur ce chemin.
      if (!(await authorizeBillingReference(pool, session.user.id, referenceId, 'upgrade-subscription'))) {
        throw new APIError('UNAUTHORIZED', { code: 'UNAUTHORIZED', message: 'Unauthorized access' })
      }
      if (input.scheduleAtPeriodEnd === true) {
        throw new APIError('BAD_REQUEST', { code: 'SCHEDULED_PLAN_CHANGE_UNSUPPORTED', message: 'A change involving a per-seat plan applies immediately' })
      }
      const annual = input.annual === true
      const stripeSub = await billing.stripeClient.subscriptions.retrieve(current.stripeSubscriptionId).catch((e: unknown) => {
        throw stripeFailure(ctx.path, e)
      })
      const items = planChangeItems(stripeSub.items.data.map((i) => ({ id: i.id, price: i.price.id })), oldPlan, target, memberCount, annual)
      await billing.stripeClient.subscriptions.update(stripeSub.id, { items, proration_behavior: 'create_prorations' }).catch((e: unknown) => {
        throw stripeFailure(ctx.path, e)
      })
      // Stripe a déjà changé l'offre (avec prorata) : si l'écriture en base échoue, l'échec est audité au
      // nom du propriétaire avec un code qui le dit (issue #26, S8) ; le webhook suivant resynchronise.
      try {
        await pool.query(`update "subscription" set "plan" = $1, "seats" = $2 where "id" = $3`, [target.name, target.seatPriceId ? memberCount : 1, current.id])
      } catch (error) {
        console.error(JSON.stringify({ billing: { recordFailed: true, stripeUpdated: true, path: ctx.path, organizationId: referenceId, stripeSubscription: stripeSub.id, plan: target.name } }), error)
        throw new APIError('INTERNAL_SERVER_ERROR', { code: SUBSCRIPTION_RECORD_FAILED, message: 'The plan was changed at Stripe but could not be recorded; it will be synchronized by the next Stripe event' })
      }
      const response = { url: `${new URL(ctx.context.baseURL).origin}${consolePath(input.returnUrl)}`, redirect: input.disableRedirect !== true }
      await recordAudit(ctx, response)
      return ctx.json(response)
    }
    // L'organisation résolue est écrite dans le corps : le plugin agit sur celle que la console a vérifiée.
    return { context: { body: { ...body, referenceId, seats: target.seatPriceId ? memberCount : 1 } } }
  }

  const rules = {
    id: 'rmm-billing',
    hooks: {
      before: [
        {
          matcher: (ctx: { path?: string }) => ORGANIZATION_SCOPED_PATHS.has(ctx.path ?? ''),
          handler: createAuthMiddleware(async (ctx) => {
            try {
              return await organizationScoped(ctx)
            } catch (error) {
              // Un refus d'un crochet `before` court-circuite le crochet `after` (et donc l'audit, S8).
              if (isAPIError(error)) {
                noteBillingFailure(ctx.path, error)
                await recordAudit(ctx, error)
              }
              throw error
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
