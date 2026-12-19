// Vérification d'une entreprise hors de France (onboarding d'une structure, issue #263, ADR 0037). Deux
// fournisseurs, écrits pour PALMI d'après leur documentation publique (aucun code repris), chacun ÉTEINT tant
// que la configuration ne l'allume pas :
//
// Sources lues le 19/12/2026 ; ce qui n'y a pas été trouvé est marqué NON VÉRIFIÉ, à confirmer en recette
// avant toute activation (ADR 0037).
//
// - VIES (Commission européenne), `POST {base}/check-vat-number { countryCode, vatNumber }` : valide un numéro
//   de TVA intracommunautaire. Vérifié (spec Swagger `swagger_publicVAT.yaml` et réponse de `{base}/check-status`) :
//   URL de base, corps de la requête, champ `valid` (booléen), `name`, `address`, erreurs dans
//   `errorWrappers[].error` ; `EL` pour la Grèce, `XI` pour l'Irlande du Nord, Royaume-Uni absent.
//   NON VÉRIFIÉ : les valeurs d'erreur (`INVALID_INPUT`, `MS_UNAVAILABLE`, `MS_MAX_CONCURRENT_REQ`,
//   `GLOBAL_MAX_CONCURRENT_REQ`…), « --- » pour un nom ou une adresse non publiés, les quotas. Une valeur
//   inconnue est lue comme une panne (`UNAVAILABLE`), jamais comme une validation.
// - Companies House (Royaume-Uni), `GET {base}/company/{numéro}`. Vérifié : URL, clé d'API en HTTP Basic (clé
//   en nom d'utilisateur, mot de passe vide), 404 inconnue, 429 au-delà de 600 requêtes par 5 minutes, valeurs
//   de `company_status` (api-enumerations, `constants.yml`). NON VÉRIFIÉ (schéma `companyProfile` illisible) :
//   les noms `company_name`, `company_number`, `type`, `sic_codes[]`, `registered_office_address { address_line_1,
//   address_line_2, locality, region, postal_code }`. Sans `company_name`, la réponse est une panne.
//
// Comme le registre français : délai d'attente, 429 remonté avec son délai, cache court des réponses
// définitives, indexé par pays ET numéro. La clé n'apparaît dans aucun message d'erreur.

import { foreignIdKind, isEuCountry, normalizeForeignId, viesCountryCode } from '../../../shared/foreign-company'
import { CompanyLookupError, parseRetryAfter, type CompanyRecord, type FetchLike } from './company-registry'

export const VIES_DEFAULT_URL = 'https://ec.europa.eu/taxation_customs/vies/rest-api'
export const COMPANIES_HOUSE_DEFAULT_URL = 'https://api.company-information.service.gov.uk'

export type ForeignProvider = 'vies' | 'companies_house'

export interface ForeignRegistry {
  /** Fournisseur actif pour ce pays, ou `null` (éteint, ou aucun fournisseur : déclaration). */
  providerFor(country: string): ForeignProvider | null
  /**
   * Fiche relue chez le fournisseur du pays. `name` vide : numéro valide, raison sociale non publiée (VIES).
   * Lève `INVALID_NUMBER`, `NOT_FOUND`, `INACTIVE`, `RATE_LIMITED` ou `UNAVAILABLE` (dont : aucun fournisseur).
   */
  lookup(country: string, number: string): Promise<CompanyRecord>
}

export interface ForeignRegistryOptions {
  /** VIES allumé (`RMM_COMPANY_VIES_ENABLED`), avec son URL de base. */
  vies?: { baseUrl: string } | null
  /** Companies House allumé (`RMM_COMPANY_UK_API_KEY`). */
  companiesHouse?: { baseUrl: string; apiKey: string } | null
  fetch?: FetchLike
  now?: () => number
  ttlMs?: number
  maxEntries?: number
  timeoutMs?: number
}

const DEFAULT_TTL_MS = 10 * 60 * 1000
const DEFAULT_MAX_ENTRIES = 500
const DEFAULT_TIMEOUT_MS = 10_000
/** Statuts Companies House d'une entreprise qui n'existe plus. */
const CH_CLOSED = new Set(['dissolved', 'closed', 'converted-closed', 'removed'])
const VIES_BUSY = new Set(['MS_MAX_CONCURRENT_REQ', 'GLOBAL_MAX_CONCURRENT_REQ'])

function text(value: unknown): string | null {
  if (typeof value !== 'string') return null
  const v = value.trim().replace(/\s+/g, ' ')
  return v.length > 0 && !/^-+$/.test(v) ? v : null
}

function baseRecord(country: string, companyId: string): Omit<CompanyRecord, 'name' | 'source'> {
  return {
    siren: '',
    siret: null,
    legalCategory: null,
    activityCode: null,
    address: null,
    postalCode: null,
    city: null,
    partialDiffusion: false,
    country,
    idKind: foreignIdKind(country),
    companyId,
  }
}

/** Fiche depuis une réponse VIES. Lève `NOT_FOUND` (numéro invalide), `INVALID_NUMBER`, `RATE_LIMITED` ou `UNAVAILABLE`. */
export function recordFromVies(body: unknown, country: string, vat: string): CompanyRecord {
  const o = (body && typeof body === 'object' ? body : {}) as { valid?: unknown; name?: unknown; address?: unknown; errorWrappers?: unknown }
  if (typeof o.valid !== 'boolean') {
    const errors = Array.isArray(o.errorWrappers) ? (o.errorWrappers as { error?: unknown }[]).map((e) => (typeof e?.error === 'string' ? e.error : '')) : []
    if (errors.includes('INVALID_INPUT')) throw new CompanyLookupError('INVALID_NUMBER', 'numéro de TVA refusé par VIES')
    if (errors.some((e) => VIES_BUSY.has(e))) throw new CompanyLookupError('RATE_LIMITED', 'VIES saturé', 30)
    throw new CompanyLookupError('UNAVAILABLE', `VIES indisponible${errors[0] ? ` (${errors[0].slice(0, 40)})` : ''}`)
  }
  if (!o.valid) throw new CompanyLookupError('NOT_FOUND', `numéro de TVA ${viesCountryCode(country)}${vat} invalide dans VIES`)
  // Une adresse VIES est un bloc de lignes : gardée telle quelle, sans découpage (code postal, ville) hasardeux.
  const address = typeof o.address === 'string' ? text(o.address.split(/\r?\n/).map((l) => l.trim()).filter(Boolean).join(', ')) : null
  return { ...baseRecord(country, vat), name: text(o.name) ?? '', address, source: 'vies' }
}

interface ChProfile {
  company_name?: unknown
  company_number?: unknown
  company_status?: unknown
  type?: unknown
  sic_codes?: unknown
  registered_office_address?: { address_line_1?: unknown; address_line_2?: unknown; locality?: unknown; region?: unknown; postal_code?: unknown } | null
}

/** Fiche depuis un profil Companies House. Lève `INACTIVE` (dissoute) ou `UNAVAILABLE` (illisible). */
export function recordFromCompaniesHouse(body: unknown, number: string): CompanyRecord {
  const p = (body && typeof body === 'object' ? body : {}) as ChProfile
  const name = text(p.company_name)
  if (!name) throw new CompanyLookupError('UNAVAILABLE', 'réponse de Companies House illisible')
  const status = text(p.company_status)
  if (status && CH_CLOSED.has(status)) throw new CompanyLookupError('INACTIVE', `entreprise ${number} : ${status}`)
  const a = p.registered_office_address ?? {}
  const sic = Array.isArray(p.sic_codes) ? (p.sic_codes as unknown[]).map(text).filter((s): s is string => !!s) : []
  return {
    ...baseRecord('GB', text(p.company_number) ?? number),
    name,
    legalCategory: text(p.type),
    activityCode: sic.length ? sic.join(', ') : null,
    address: [text(a.address_line_1), text(a.address_line_2)].filter(Boolean).join(', ') || null,
    postalCode: text(a.postal_code),
    city: [text(a.locality), text(a.region)].filter(Boolean).join(', ') || null,
    source: 'companies_house',
  }
}

type Cached = { at: number; value: CompanyRecord } | { at: number; error: CompanyLookupError }

export function createForeignRegistry(options: ForeignRegistryOptions = {}): ForeignRegistry {
  const doFetch: FetchLike = options.fetch ?? ((input, init) => fetch(input, init))
  const now = options.now ?? Date.now
  const ttl = options.ttlMs ?? DEFAULT_TTL_MS
  const maxEntries = options.maxEntries ?? DEFAULT_MAX_ENTRIES
  const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS
  const vies = options.vies ? { baseUrl: options.vies.baseUrl.replace(/\/+$/, '') } : null
  const ch = options.companiesHouse ? { baseUrl: options.companiesHouse.baseUrl.replace(/\/+$/, ''), auth: `Basic ${Buffer.from(`${options.companiesHouse.apiKey}:`).toString('base64')}` } : null
  const cache = new Map<string, Cached>()

  function remember(key: string, entry: Cached) {
    cache.delete(key)
    cache.set(key, entry)
    while (cache.size > maxEntries) {
      const oldest = cache.keys().next().value
      if (oldest === undefined) break
      cache.delete(oldest)
    }
  }

  async function call(label: string, url: string, init: RequestInit): Promise<Response> {
    try {
      return await doFetch(url, { ...init, signal: AbortSignal.timeout(timeoutMs) })
    } catch (error) {
      throw new CompanyLookupError('UNAVAILABLE', `${label} injoignable : ${error instanceof Error ? error.name : 'erreur réseau'}`)
    }
  }

  async function json(label: string, res: Response): Promise<unknown> {
    try {
      return await res.json()
    } catch {
      throw new CompanyLookupError('UNAVAILABLE', `réponse de ${label} illisible`)
    }
  }

  async function fromVies(country: string, vat: string): Promise<CompanyRecord> {
    if (!vies) throw new CompanyLookupError('UNAVAILABLE', 'VIES éteint')
    const res = await call('VIES', `${vies.baseUrl}/check-vat-number`, {
      method: 'POST',
      headers: { accept: 'application/json', 'content-type': 'application/json' },
      body: JSON.stringify({ countryCode: viesCountryCode(country), vatNumber: vat }),
    })
    if (res.status === 429) throw new CompanyLookupError('RATE_LIMITED', 'quota de VIES atteint', parseRetryAfter(res.headers.get('retry-after')))
    // VIES rend ses erreurs métier en 200 comme en 4xx/5xx : le corps est lu dans les deux cas.
    const body = await json('VIES', res).catch((error: unknown) => {
      if (!res.ok) throw new CompanyLookupError('UNAVAILABLE', `VIES en erreur (${res.status})`)
      throw error
    })
    return recordFromVies(body, country, vat)
  }

  async function fromCompaniesHouse(number: string): Promise<CompanyRecord> {
    if (!ch) throw new CompanyLookupError('UNAVAILABLE', 'Companies House éteint')
    const res = await call('Companies House', `${ch.baseUrl}/company/${encodeURIComponent(number)}`, { method: 'GET', headers: { accept: 'application/json', authorization: ch.auth } })
    if (res.status === 404) throw new CompanyLookupError('NOT_FOUND', `aucune entreprise ${number} à Companies House`)
    if (res.status === 429) throw new CompanyLookupError('RATE_LIMITED', 'quota de Companies House atteint', parseRetryAfter(res.headers.get('retry-after')))
    // 401 : clé refusée (configuration) ; rien de la clé dans le message.
    if (!res.ok) throw new CompanyLookupError('UNAVAILABLE', `Companies House en erreur (${res.status})`)
    return recordFromCompaniesHouse(await json('Companies House', res), number)
  }

  function providerFor(country: string): ForeignProvider | null {
    if (isEuCountry(country)) return vies ? 'vies' : null
    if (country === 'GB') return ch ? 'companies_house' : null
    return null
  }

  return {
    providerFor,
    async lookup(country, number) {
      const provider = providerFor(country)
      if (!provider) throw new CompanyLookupError('UNAVAILABLE', `aucun fournisseur actif pour ${country}`)
      const id = normalizeForeignId(country, number)
      if (!id) throw new CompanyLookupError('INVALID_NUMBER', 'identifiant invalide pour ce pays')
      const key = `${country}:${id}`
      const hit = cache.get(key)
      if (hit && now() - hit.at < ttl) {
        if ('error' in hit) throw hit.error
        return hit.value
      }
      try {
        const value = provider === 'vies' ? await fromVies(country, id) : await fromCompaniesHouse(id)
        remember(key, { at: now(), value })
        return value
      } catch (error) {
        if (error instanceof CompanyLookupError && (error.code === 'NOT_FOUND' || error.code === 'INACTIVE')) remember(key, { at: now(), error })
        throw error
      }
    },
  }
}
