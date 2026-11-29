// Client Stripe SIMULÉ pour les tests de facturation : aucune requête réseau, aucun secret. Il garde en
// mémoire les clients, prix et abonnements, et enregistre chaque appel pour les assertions.
//
// Seule la vérification des webhooks est la VRAIE : `Stripe.webhooks` (statique, calcul HMAC local,
// sans clé d'API) ; les tests signent leurs événements avec un secret généré dans le test.
import { createHmac } from 'node:crypto'

import Stripe from 'stripe'

type Obj = Record<string, any>

export interface FakeCall {
  method: string
  args: unknown[]
}

const DAY = 24 * 3600

/** Liste Stripe : à la fois promesse (`await list(...)`) et itérable asynchrone (`for await`). */
function list<T>(data: T[]) {
  const page = { object: 'list', data, has_more: false }
  return Object.assign(Promise.resolve(page), {
    async *[Symbol.asyncIterator]() {
      for (const item of data) yield item
    },
  })
}

function missing(id: string): Error {
  return Object.assign(new Error(`No such object: '${id}'`), { code: 'resource_missing', type: 'StripeInvalidRequestError' })
}

export function createFakeStripe() {
  let n = 0
  const next = (prefix: string) => `${prefix}_test_${++n}`
  const calls: FakeCall[] = []
  const customers = new Map<string, Obj>()
  const subscriptions = new Map<string, Obj>()
  const checkoutSessions = new Map<string, Obj>()
  // Pannes et refus simulés de l'API Stripe (`failNext`, `rejectNext`) : l'appel suivant à la méthode lève.
  const failures = new Map<string, (() => Error)[]>()
  const record = (method: string, ...args: unknown[]) => {
    calls.push({ method, args })
    const pending = failures.get(method) ?? []
    const failure = pending.shift()
    if (failure) throw failure()
  }

  const price = (id: string): Obj => ({ id, object: 'price', lookup_key: null, recurring: { interval: 'month', usage_type: 'licensed' } })

  function applyItems(sub: Obj, items: Obj[]) {
    const now = Math.floor(Date.now() / 1000)
    for (const change of items) {
      if (change.id) {
        const idx = sub.items.data.findIndex((i: Obj) => i.id === change.id)
        if (idx < 0) throw missing(change.id)
        if (change.deleted) {
          sub.items.data.splice(idx, 1)
          continue
        }
        const item = sub.items.data[idx]
        if (change.price) item.price = price(change.price)
        if (change.quantity !== undefined) item.quantity = change.quantity
      } else {
        sub.items.data.push({ id: next('si'), object: 'subscription_item', price: price(change.price), quantity: change.quantity ?? 1, current_period_start: now, current_period_end: now + 30 * DAY })
      }
    }
  }

  const client = {
    customers: {
      search: async (params: Obj) => {
        record('customers.search', params)
        return { object: 'search_result', data: [], has_more: false }
      },
      list: (params: Obj) => {
        record('customers.list', params)
        return list([...customers.values()])
      },
      create: async (params: Obj) => {
        record('customers.create', params)
        const customer = { id: next('cus'), object: 'customer', deleted: false, ...params }
        customers.set(customer.id, customer)
        return customer
      },
      retrieve: async (id: string) => {
        record('customers.retrieve', id)
        const customer = customers.get(id)
        if (!customer) throw missing(id)
        return customer
      },
      update: async (id: string, params: Obj) => {
        record('customers.update', id, params)
        const customer = customers.get(id)
        if (!customer) throw missing(id)
        Object.assign(customer, params)
        return customer
      },
    },
    prices: {
      retrieve: async (id: string) => {
        record('prices.retrieve', id)
        return price(id)
      },
      list: (params: Obj) => {
        record('prices.list', params)
        return list<Obj>([])
      },
    },
    subscriptions: {
      list: (params: Obj) => {
        record('subscriptions.list', params)
        return list([...subscriptions.values()].filter((s) => !params?.customer || s.customer === params.customer))
      },
      retrieve: async (id: string) => {
        record('subscriptions.retrieve', id)
        const sub = subscriptions.get(id)
        if (!sub) throw missing(id)
        return structuredClone(sub)
      },
      update: async (id: string, params: Obj) => {
        record('subscriptions.update', id, params)
        const sub = subscriptions.get(id)
        if (!sub) throw missing(id)
        if (params.items) applyItems(sub, params.items)
        if (params.cancel_at_period_end !== undefined) sub.cancel_at_period_end = params.cancel_at_period_end
        return structuredClone(sub)
      },
    },
    subscriptionSchedules: {
      list: (params: Obj) => {
        record('subscriptionSchedules.list', params)
        return list<Obj>([])
      },
    },
    checkout: {
      sessions: {
        create: async (params: Obj) => {
          record('checkout.sessions.create', params)
          const id = next('cs')
          const session = { id, object: 'checkout.session', url: `https://checkout.stripe.invalid/${id}`, mode: params.mode, customer: params.customer, client_reference_id: params.client_reference_id, metadata: params.metadata, subscription: null, payment_status: 'unpaid', params }
          checkoutSessions.set(id, session)
          return session
        },
        retrieve: async (id: string) => {
          record('checkout.sessions.retrieve', id)
          const session = checkoutSessions.get(id)
          if (!session) throw missing(id)
          return session
        },
      },
    },
    billingPortal: {
      sessions: {
        create: async (params: Obj) => {
          record('billingPortal.sessions.create', params)
          const id = next('bps')
          return { id, object: 'billing_portal.session', url: `https://billing.stripe.invalid/${id}`, ...params }
        },
      },
    },
    webhooks: Stripe.webhooks,
  }

  /** « Stripe » crée l'abonnement à l'issue du paiement (ce que ferait Checkout). */
  function createSubscription(customer: string, items: { price: string; quantity: number }[], metadata: Obj = {}, status = 'active'): Obj {
    const now = Math.floor(Date.now() / 1000)
    const sub: Obj = {
      id: next('sub'),
      object: 'subscription',
      customer,
      status,
      metadata,
      cancel_at_period_end: false,
      cancel_at: null,
      canceled_at: null,
      ended_at: null,
      trial_start: null,
      trial_end: null,
      schedule: null,
      items: { object: 'list', data: [] },
    }
    applyItems(sub, items.map((i) => ({ price: i.price, quantity: i.quantity })))
    sub.items.data.forEach((i: Obj) => {
      i.current_period_start = now
      i.current_period_end = now + 30 * DAY
    })
    subscriptions.set(sub.id, sub)
    return sub
  }

  return {
    client: client as unknown as Stripe,
    calls,
    customers,
    subscriptions,
    createSubscription,
    callsTo: (method: string) => calls.filter((c) => c.method === method),
    /** Le prochain appel à `method` (ex. `subscriptions.retrieve`) échoue comme une panne réseau. */
    failNext: (method: string) => {
      failures.set(method, [...(failures.get(method) ?? []), () => Object.assign(new Error(`panne simulée de l'API Stripe (${method})`), { type: 'StripeConnectionError' })])
    },
    /** Le prochain appel à `method` est refusé par Stripe (400) avec ce message (et ce code, s'il y en a un). */
    rejectNext: (method: string, message: string, code?: string) => {
      failures.set(method, [...(failures.get(method) ?? []), () => Object.assign(new Error(message), { type: 'StripeInvalidRequestError', statusCode: 400, ...(code ? { code } : {}) })])
    },
  }
}

let eventSeq = 0

/** Événement Stripe (forme de l'API) autour d'un objet. */
export function stripeEvent(type: string, object: Obj): Obj {
  eventSeq += 1
  return { id: `evt_test_${Date.now()}_${eventSeq}`, object: 'event', type, created: Math.floor(Date.now() / 1000), livemode: false, data: { object: structuredClone(object) } }
}

/** En-tête `Stripe-Signature` (schéma v1 : HMAC-SHA256 de « t.charge utile »). */
export function signStripePayload(payload: string, secret: string, timestamp = Math.floor(Date.now() / 1000)): string {
  const signature = createHmac('sha256', secret).update(`${timestamp}.${payload}`).digest('hex')
  return `t=${timestamp},v1=${signature}`
}
