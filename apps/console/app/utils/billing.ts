// Facturation (lot 12) : logique d'affichage sans dépendance à Nuxt (testée unitairement).
import { isPortalConfigurationMessage, PORTAL_CONFIGURATION_ERROR } from '#shared/billing'

/** Statuts Stripe où l'abonnement est en cours (actif ou en essai) : un seul par organisation. */
export const LIVE_STATUSES = ['active', 'trialing'] as const

export function isLive(subscription: { status: string } | null | undefined): boolean {
  return !!subscription && (LIVE_STATUSES as readonly string[]).includes(subscription.status)
}

/** Codes d'erreur de la facturation traduits dans `billing.errors.<CODE>`. */
export const BILLING_ERROR_CODES = [
  'ALREADY_SUBSCRIBED_PLAN',
  'INTERNAL_ORGANIZATION_NOT_BILLABLE',
  'BILLING_FORBIDDEN',
  'UNAUTHORIZED',
  'SUBSCRIPTION_NOT_FOUND',
  'SUBSCRIPTION_NOT_ACTIVE',
  'SUBSCRIPTION_NOT_PENDING_CHANGE',
  'CUSTOMER_NOT_FOUND',
  'UNABLE_TO_CREATE_CUSTOMER',
  'UNABLE_TO_CREATE_BILLING_PORTAL',
  'SUBSCRIPTION_PLAN_NOT_FOUND',
  'SCHEDULED_PLAN_CHANGE_UNSUPPORTED',
  // Offre changée chez Stripe, enregistrement en base impossible (issue #26) : resynchronisée au webhook.
  'SUBSCRIPTION_UPDATED_AT_STRIPE_NOT_RECORDED',
  PORTAL_CONFIGURATION_ERROR,
] as const

/**
 * Message à afficher pour une erreur de la facturation. Un refus de Stripe dû à la configuration du
 * portail client est reconnu par son code (donné par le serveur) ou, à défaut, par le message de
 * Stripe ; toute autre erreur inconnue reste générique (le serveur journalise le message de Stripe).
 */
export function billingErrorKey(error: { code?: string; status?: number; message?: string } | null | undefined): string {
  const code = error?.code
  if (code && (BILLING_ERROR_CODES as readonly string[]).includes(code)) return `billing.errors.${code}`
  if (isPortalConfigurationMessage(error?.message)) return `billing.errors.${PORTAL_CONFIGURATION_ERROR}`
  return 'errors.generic'
}

/** Statuts d'abonnement Stripe affichés (`billing.status.<statut>`). */
export const SUBSCRIPTION_STATUSES = ['active', 'trialing', 'past_due', 'unpaid', 'paused', 'incomplete', 'incomplete_expired', 'canceled'] as const

export function statusKey(status: string): string {
  return (SUBSCRIPTION_STATUSES as readonly string[]).includes(status) ? `billing.status.${status}` : 'billing.status.unknown'
}

export function statusTone(status: string): { cls: string; icon: string } {
  switch (status) {
    case 'active':
      return { cls: 'bg-(--ok-soft) text-(--ok)', icon: 'check-circle' }
    case 'trialing':
      return { cls: 'bg-(--accent-soft) text-(--accent-strong)', icon: 'schedule' }
    case 'past_due':
    case 'unpaid':
      return { cls: 'bg-(--err-soft) text-(--err)', icon: 'error' }
    case 'paused':
    case 'incomplete':
      return { cls: 'bg-(--warn-soft) text-(--warn)', icon: 'warning' }
    default:
      return { cls: 'bg-(--surface-2) text-(--text-2)', icon: 'block' }
  }
}

/** Échéance à afficher : fin d'essai, résiliation programmée, ou prochain renouvellement. */
export function nextMilestone(sub: { status: string; periodEnd: string | null; trialEnd: string | null; cancelAtPeriodEnd: boolean | null; cancelAt: string | null }):
  | { kind: 'trialEnds' | 'cancels' | 'renews'; date: string }
  | null {
  if (sub.cancelAt) return { kind: 'cancels', date: sub.cancelAt }
  if (sub.cancelAtPeriodEnd && sub.periodEnd) return { kind: 'cancels', date: sub.periodEnd }
  if (sub.status === 'trialing' && sub.trialEnd) return { kind: 'trialEnds', date: sub.trialEnd }
  if (sub.periodEnd) return { kind: 'renews', date: sub.periodEnd }
  return null
}

/**
 * Lien renvoyé par Stripe à suivre (paiement, portail client), ou `null` quand le serveur a modifié
 * l'abonnement sur place et renvoie vers la console elle-même.
 */
export function externalRedirect(url: string | null | undefined, origin: string): string | null {
  if (!url) return null
  try {
    return new URL(url, origin).origin === origin ? null : url
  } catch {
    return null
  }
}
