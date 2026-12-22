// Facturation (lot 12) : configuration facultative (O3, O6), offres déclarées par configuration,
// reconnaissance de l'organisation interne et description des entrées d'audit.
import { describe, expect, it } from 'vitest'

import { describeAuthAction } from '../../server/lib/audit'
import { isInternalOrganization, planChangeItems, planLineItems } from '../../server/lib/billing'
import { ConfigError, ignoredBillingVariables, loadBillingConfig, loadConfig, loadHostingMode, parseBillingPlans } from '../../server/lib/config'

const base = { DATABASE_URL: 'postgres://x', BETTER_AUTH_URL: 'https://console.example.test/', BETTER_AUTH_SECRET: 'x'.repeat(32) }
// Valeurs factices : aucune clé Stripe, même de test, dans le dépôt.
const stripeEnv = {
  STRIPE_SECRET_KEY: 'rk_test_factice',
  STRIPE_WEBHOOK_SECRET: 'factice-secret',
  RMM_BILLING_PLANS: JSON.stringify([{ name: 'standard', label: 'Standard', priceId: 'prix-standard', seatPriceId: 'prix-siege', trialDays: 14 }]),
}
const billingEnv = { RMM_HOSTING_MODE: 'hosted', ...stripeEnv }

describe('configuration de la facturation', () => {
  it('sans aucune variable Stripe : facturation absente, la console démarre', () => {
    expect(loadBillingConfig({})).toBeNull()
    expect(loadConfig(base).billing).toBeNull()
    expect(loadConfig({ ...base, STRIPE_SECRET_KEY: '  ', RMM_BILLING_PLANS: '' }).billing).toBeNull()
  })

  it('mode d’exploitation : auto-hébergé par défaut, valeur inconnue refusée', () => {
    expect(loadHostingMode({})).toBe('self-hosted')
    expect(loadHostingMode({ RMM_HOSTING_MODE: ' ' })).toBe('self-hosted')
    expect(loadHostingMode({ RMM_HOSTING_MODE: 'hosted' })).toBe('hosted')
    expect(() => loadConfig({ ...base, RMM_HOSTING_MODE: 'saas' })).toThrow(/self-hosted ou hosted/)
  })

  it('auto-hébergé : variables Stripe ignorées, complètes ou non, et signalées par leur seul nom', () => {
    for (const mode of [{}, { RMM_HOSTING_MODE: 'self-hosted' }]) {
      expect(loadConfig({ ...base, ...mode }).billing).toBeNull()
      expect(ignoredBillingVariables({ ...base, ...mode })).toEqual([])
      expect(loadConfig({ ...base, ...stripeEnv, ...mode }).billing).toBeNull()
      expect(ignoredBillingVariables({ ...stripeEnv, ...mode })).toEqual(['STRIPE_SECRET_KEY', 'STRIPE_WEBHOOK_SECRET', 'RMM_BILLING_PLANS'])
      expect(loadConfig({ ...base, ...mode, STRIPE_SECRET_KEY: 'factice-cle' }).billing).toBeNull()
    }
    expect(ignoredBillingVariables(billingEnv)).toEqual([])
  })

  it('complète : offres lues depuis la configuration', () => {
    const billing = loadConfig({ ...base, ...billingEnv }).billing
    expect(billing).toEqual({
      stripeMode: 'test',
      stripeSecretKey: 'rk_test_factice',
      stripeWebhookSecret: 'factice-secret',
      plans: [{ name: 'standard', label: 'Standard', priceId: 'prix-standard', seatPriceId: 'prix-siege', trialDays: 14 }],
    })
  })

  it('mode Stripe : une clé de test en production ou une clé réelle hors production est refusée (issue #27)', () => {
    const prod = { ...billingEnv, NODE_ENV: 'production' }
    // Production sans mode déclaré : `live` par défaut, une clé de test est refusée, sans citer la clé.
    expect(() => loadBillingConfig(prod)).toThrow(/clé de test alors que le mode Stripe est « live »/)
    expect(() => loadBillingConfig({ ...prod, STRIPE_SECRET_KEY: 'sk_test_factice' })).toThrow(ConfigError)
    try {
      loadBillingConfig(prod)
    } catch (error) {
      expect(String(error)).not.toContain('rk_test_factice')
    }
    expect(loadBillingConfig({ ...prod, STRIPE_SECRET_KEY: 'rk_live_factice' })?.stripeMode).toBe('live')
    expect(loadBillingConfig({ ...prod, STRIPE_SECRET_KEY: 'sk_live_factice' })?.stripeMode).toBe('live')
    // Préproduction (image en production) : mode déclaré.
    expect(loadBillingConfig({ ...prod, RMM_BILLING_STRIPE_MODE: 'test' })?.stripeMode).toBe('test')
    expect(() => loadBillingConfig({ ...prod, RMM_BILLING_STRIPE_MODE: 'test', STRIPE_SECRET_KEY: 'sk_live_factice' })).toThrow(ConfigError)
    // Hors production : `test` par défaut, une clé réelle n'est admise que déclarée.
    expect(() => loadBillingConfig({ ...billingEnv, STRIPE_SECRET_KEY: 'sk_live_factice' })).toThrow(/clé de production alors que le mode Stripe est « test »/)
    expect(loadBillingConfig({ ...billingEnv, STRIPE_SECRET_KEY: 'sk_live_factice', RMM_BILLING_STRIPE_MODE: 'live' })?.stripeMode).toBe('live')
    // Mode inconnu, clé sans préfixe Stripe (clé publiable comprise) : refusés.
    expect(() => loadBillingConfig({ ...billingEnv, RMM_BILLING_STRIPE_MODE: 'prod' })).toThrow(/live ou test/)
    for (const key of ['factice-cle', 'pk_test_factice', 'whsec_factice']) {
      expect(() => loadBillingConfig({ ...billingEnv, STRIPE_SECRET_KEY: key }), key).toThrow(/sk_live_/)
    }
  })

  it('hébergé, partielle ou absente : refusée (jamais désactivée en silence)', () => {
    expect(() => loadBillingConfig({ RMM_HOSTING_MODE: 'hosted' })).toThrow(/STRIPE_SECRET_KEY, STRIPE_WEBHOOK_SECRET, RMM_BILLING_PLANS/)
    expect(() => loadBillingConfig({ RMM_HOSTING_MODE: 'hosted', STRIPE_SECRET_KEY: 'factice-cle' })).toThrow(/STRIPE_WEBHOOK_SECRET, RMM_BILLING_PLANS/)
    expect(() => loadBillingConfig({ ...billingEnv, STRIPE_WEBHOOK_SECRET: '' })).toThrow(ConfigError)
    expect(() => loadConfig({ ...base, RMM_HOSTING_MODE: 'hosted', RMM_BILLING_PLANS: billingEnv.RMM_BILLING_PLANS })).toThrow(ConfigError)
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

describe("changement d'offre : lignes de l'abonnement Stripe (sièges = membres)", () => {
  const flat = { name: 'forfait', priceId: 'p_flat', annualPriceId: 'p_flat_an' }
  const seatOnly = { name: 'siege', priceId: 'p_seat', seatPriceId: 'p_seat' }
  const based = { name: 'premium', priceId: 'p_base', seatPriceId: 'p_seat_premium' }

  it('lignes d’une offre : base à 1, sièges au nombre de membres (au moins 1)', () => {
    expect(planLineItems(seatOnly, 3, false)).toEqual([{ role: 'seat', price: 'p_seat', quantity: 3 }])
    expect(planLineItems(based, 3, false)).toEqual([
      { role: 'base', price: 'p_base', quantity: 1 },
      { role: 'seat', price: 'p_seat_premium', quantity: 3 },
    ])
    expect(planLineItems(flat, 3, true)).toEqual([{ role: 'base', price: 'p_flat_an', quantity: 1 }])
    expect(planLineItems(seatOnly, 0, false)[0]?.quantity).toBe(1)
  })

  it('forfait → au siège : la ligne existante prend le prix au siège et la quantité = membres', () => {
    expect(planChangeItems([{ id: 'si_1', price: 'p_flat' }], flat, seatOnly, 4, false)).toEqual([{ id: 'si_1', price: 'p_seat', quantity: 4 }])
  })

  it('forfait → base + siège : base remplacée, ligne de sièges ajoutée', () => {
    expect(planChangeItems([{ id: 'si_1', price: 'p_flat' }], flat, based, 4, false)).toEqual([
      { id: 'si_1', price: 'p_base', quantity: 1 },
      { price: 'p_seat_premium', quantity: 4 },
    ])
  })

  it('base + siège → forfait : base remplacée, ligne de sièges supprimée ; lignes étrangères intactes', () => {
    expect(planChangeItems([{ id: 'si_1', price: 'p_base' }, { id: 'si_2', price: 'p_seat_premium' }, { id: 'si_3', price: 'p_autre' }], based, flat, 4, false)).toEqual([
      { id: 'si_1', price: 'p_flat', quantity: 1 },
      { id: 'si_2', deleted: true },
    ])
  })

  it('offre précédente inconnue : toutes ses lignes sont remplacées', () => {
    expect(planChangeItems([{ id: 'si_1', price: 'p_ancien' }, { id: 'si_2', price: 'p_ancien_siege' }], undefined, seatOnly, 2, false)).toEqual([
      { id: 'si_1', price: 'p_seat', quantity: 2 },
      { id: 'si_2', deleted: true },
    ])
  })
})
