// Écran « Facturation » (lot 12) : logique d'affichage et traductions des clés construites.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { BILLING_ERROR_CODES, billingErrorKey, externalRedirect, nextMilestone, statusKey, SUBSCRIPTION_STATUSES } from '../../app/utils/billing'

type Tree = { [key: string]: string | Tree }
const load = (code: string) => JSON.parse(readFileSync(new URL(`../../i18n/locales/${code}.json`, import.meta.url), 'utf8')) as Tree
const has = (tree: Tree, key: string) => typeof key.split('.').reduce<Tree | string | undefined>((node, k) => (node && typeof node === 'object' ? node[k] : undefined), tree) === 'string'

describe('écran Facturation', () => {
  it('clés construites présentes en FR et en EN', () => {
    const keys = [
      ...SUBSCRIPTION_STATUSES.map(statusKey),
      statusKey('autre'),
      ...BILLING_ERROR_CODES.map((code) => billingErrorKey({ code })),
      ...['trialEnds', 'cancels', 'renews'].map((k) => `billing.milestone.${k}`),
      'settings.nav.billing',
    ]
    for (const code of ['fr', 'en']) expect(keys.filter((k) => !has(load(code), k))).toEqual([])
  })

  it('erreur inconnue : message générique', () => {
    expect(billingErrorKey({ code: 'RIEN' })).toBe('errors.generic')
    expect(billingErrorKey(null)).toBe('errors.generic')
    expect(billingErrorKey({ code: 'ALREADY_SUBSCRIBED_PLAN' })).toBe('billing.errors.ALREADY_SUBSCRIBED_PLAN')
  })

  it('refus de Stripe dû à la configuration du portail client : message dédié (code du serveur ou message de Stripe)', () => {
    const key = 'billing.errors.STRIPE_PORTAL_CONFIGURATION'
    expect(billingErrorKey({ code: 'STRIPE_PORTAL_CONFIGURATION', status: 400 })).toBe(key)
    // Message renvoyé par Stripe en recette (mode test), sans code.
    expect(billingErrorKey({ status: 400, message: 'This subscription cannot be updated because the subscription update feature in the portal configuration is disabled.' })).toBe(key)
    expect(billingErrorKey({ status: 400, message: 'No configuration provided and your test mode default configuration has not been created.' })).toBe(key)
    expect(billingErrorKey({ status: 400, message: 'Your card was declined.' })).toBe('errors.generic')
  })

  it('échéance : résiliation, fin d’essai, puis renouvellement', () => {
    const base = { status: 'active', periodEnd: '2026-12-31T00:00:00Z', trialEnd: null, cancelAtPeriodEnd: false, cancelAt: null }
    expect(nextMilestone(base)).toEqual({ kind: 'renews', date: base.periodEnd })
    expect(nextMilestone({ ...base, cancelAtPeriodEnd: true })).toEqual({ kind: 'cancels', date: base.periodEnd })
    expect(nextMilestone({ ...base, cancelAt: '2026-12-15T00:00:00Z' })).toEqual({ kind: 'cancels', date: '2026-12-15T00:00:00Z' })
    expect(nextMilestone({ ...base, status: 'trialing', trialEnd: '2026-12-10T00:00:00Z' })).toEqual({ kind: 'trialEnds', date: '2026-12-10T00:00:00Z' })
    expect(nextMilestone({ ...base, periodEnd: null })).toBeNull()
  })

  it('redirection : seulement vers Stripe, jamais vers la console elle-même', () => {
    const origin = 'https://console.example.test'
    expect(externalRedirect('https://checkout.stripe.com/c/pay/x', origin)).toBe('https://checkout.stripe.com/c/pay/x')
    expect(externalRedirect(`${origin}/settings/billing`, origin)).toBeNull()
    expect(externalRedirect(undefined, origin)).toBeNull()
  })
})
