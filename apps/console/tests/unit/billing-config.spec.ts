// Facturation (lot 12) : configuration facultative (O3, O6), offres déclarées par configuration,
// reconnaissance de l'organisation interne et description des entrées d'audit.
import { describe, expect, it } from 'vitest'

import { describeAuthAction } from '../../server/lib/audit'
import { isInternalOrganization } from '../../server/lib/billing'
import { ConfigError, loadBillingConfig, loadConfig, parseBillingPlans } from '../../server/lib/config'

const base = { DATABASE_URL: 'postgres://x', BETTER_AUTH_URL: 'https://console.example.test/', BETTER_AUTH_SECRET: 'x'.repeat(32) }
// Valeurs factices : aucune clé Stripe, même de test, dans le dépôt.
const billingEnv = {
  STRIPE_SECRET_KEY: 'factice-cle',
  STRIPE_WEBHOOK_SECRET: 'factice-secret',
  RMM_BILLING_PLANS: JSON.stringify([{ name: 'standard', label: 'Standard', priceId: 'prix-standard', seatPriceId: 'prix-siege', trialDays: 14 }]),
}

describe('configuration de la facturation', () => {
  it('sans aucune variable Stripe : facturation absente, la console démarre', () => {
    expect(loadBillingConfig({})).toBeNull()
    expect(loadConfig(base).billing).toBeNull()
    expect(loadConfig({ ...base, STRIPE_SECRET_KEY: '  ', RMM_BILLING_PLANS: '' }).billing).toBeNull()
  })

  it('complète : offres lues depuis la configuration', () => {
    const billing = loadConfig({ ...base, ...billingEnv }).billing
    expect(billing).toEqual({
      stripeSecretKey: 'factice-cle',
      stripeWebhookSecret: 'factice-secret',
      plans: [{ name: 'standard', label: 'Standard', priceId: 'prix-standard', seatPriceId: 'prix-siege', trialDays: 14 }],
    })
  })

  it('partielle : refusée (jamais désactivée en silence)', () => {
    expect(() => loadBillingConfig({ STRIPE_SECRET_KEY: 'factice-cle' })).toThrow(/STRIPE_WEBHOOK_SECRET, RMM_BILLING_PLANS/)
    expect(() => loadBillingConfig({ ...billingEnv, STRIPE_WEBHOOK_SECRET: '' })).toThrow(ConfigError)
    expect(() => loadConfig({ ...base, RMM_BILLING_PLANS: billingEnv.RMM_BILLING_PLANS })).toThrow(ConfigError)
  })

  it('offres invalides refusées', () => {
    const bad = (v: unknown) => () => parseBillingPlans(JSON.stringify(v))
    expect(() => parseBillingPlans('pas du json')).toThrow(ConfigError)
    expect(bad([])).toThrow(ConfigError)
    expect(bad({ name: 'a', priceId: 'p' })).toThrow(ConfigError)
    expect(bad([{ name: 'Standard', priceId: 'p' }])).toThrow(/name/)
    expect(bad([{ name: 'a' }])).toThrow(/priceId/)
    expect(bad([{ name: 'a', priceId: 'p' }, { name: 'a', priceId: 'q' }])).toThrow(/deux fois/)
    expect(bad([{ name: 'a', priceId: 'p', seatPrice: 's' }])).toThrow(/inconnu/)
    expect(bad([{ name: 'a', priceId: 'p', limits: { machines: 10 } }])).toThrow(/inconnu/)
    expect(bad([{ name: 'a', priceId: 'p', seatPriceId: 's', annualPriceId: 'y' }])).toThrow(/combinent/)
    expect(bad([{ name: 'a', priceId: 'p', trialDays: 0 }])).toThrow(/trialDays/)
    expect(bad([{ name: 'a', priceId: 'p', trialDays: 1.5 }])).toThrow(/trialDays/)
  })
})

describe('organisation interne', () => {
  it('reconnue par ses métadonnées (CLI d’amorçage), en texte ou en objet', () => {
    expect(isInternalOrganization(JSON.stringify({ rmm: { kind: 'internal', billing: 'free' } }))).toBe(true)
    expect(isInternalOrganization({ rmm: { billing: 'free' } })).toBe(true)
    expect(isInternalOrganization(JSON.stringify({ rmm: { kind: 'client' } }))).toBe(false)
    expect(isInternalOrganization(null)).toBe(false)
    expect(isInternalOrganization('{pas du json')).toBe(false)
  })
})

describe('audit des actions de facturation', () => {
  it('souscription, résiliation, portail : rattachées à l’organisation (referenceId)', () => {
    expect(describeAuthAction('/subscription/upgrade', { referenceId: 'org-1', plan: 'standard' }, { url: 'x' })).toMatchObject({
      action: 'billing.subscription.upgrade',
      organizationId: 'org-1',
      details: { plan: 'standard' },
    })
    expect(describeAuthAction('/subscription/cancel', { referenceId: 'org-1' }, undefined)?.action).toBe('billing.subscription.cancel')
    expect(describeAuthAction('/subscription/billing-portal', { referenceId: 'org-1' }, {})?.action).toBe('billing.portal.open')
  })

  it('webhook : seul un refus est décrit ici', () => {
    expect(describeAuthAction('/stripe/webhook', undefined, undefined)?.action).toBe('billing.webhook.rejected')
    expect(describeAuthAction('/stripe/webhook', undefined, { success: true })).toBeNull()
  })
})
