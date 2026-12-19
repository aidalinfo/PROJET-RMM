// Fiche d'une entreprise française par son SIREN ou son SIRET (onboarding d'une structure, issue #253).
//
// Source : API publique « Recherche d'entreprises » (recherche-entreprises.api.gouv.fr, DINUM), gratuite
// et sans clé. Écrit pour PALMI ; inspiré, sans en reprendre le code, de la lecture de cette API faite
// dans powerpackages (`company-registry-fr`, auteur Pulse myIT). Ni Pappers ni INPI.
//
// Contrat lu (sous-ensemble de `GET /search?q=<numéro>`) :
// - `results[].siren`, `nom_complet`, `nom_raison_sociale`, `nature_juridique` (code INSEE),
//   `activite_principale` (code NAF), `etat_administratif` (`A` active, `C` cessée), `statut_diffusion`
//   (`O` public, `P` partiel : adresse masquée), `siege` ;
// - `results[].matching_etablissements[]` quand la recherche porte sur un SIRET : `siret`,
//   `etat_administratif` (`A` actif, `F` fermé), `adresse`, `code_postal`, `libelle_commune`.
//
// Quota de l'API (7 requêtes par seconde et par IP, annoncé par la documentation) : un 429 n'est pas
// repris ici ; il remonte avec son délai (`Retry-After`) pour que la route réponde 429 à son tour. Cache
// court en mémoire (réponses positives et « introuvable ») pour ne pas solliciter l'API à chaque frappe.

import { parseCompanyNumber, type CompanyNumberKind } from '../../../shared/company-number'
import type { ForeignIdKind } from '../../../shared/foreign-company'

export const COMPANY_REGISTRY_DEFAULT_URL = 'https://recherche-entreprises.api.gouv.fr'

export interface CompanyRecord {
  siren: string
  /** SIRET de l'établissement saisi, ou celui du siège si la saisie était un SIREN. */
  siret: string | null
  name: string
  /** Code de catégorie juridique INSEE (« 5710 »), tel que rendu par l'API. */
  legalCategory: string | null
  /** Code NAF/APE (« 62.02A »). */
  activityCode: string | null
  address: string | null
  postalCode: string | null
  city: string | null
  /** Diffusion partielle (personne physique ayant demandé l'anonymisation) : adresse absente. */
  partialDiffusion: boolean
  // Entreprise hors de France (issue #263, ADR 0037). Champs absents pour une entreprise française, dont la
  // fiche reste celle de #253 ; `siren` vaut alors la chaîne vide et `siret` `null`.
  /** Pays (ISO 3166-1 alpha-2). */
  country?: string
  idKind?: ForeignIdKind
  /** Identifiant normalisé (TVA sans préfixe pays, numéro Companies House, numéro d'immatriculation). */
  companyId?: string
  /** D'où vient la fiche : un fournisseur, ou la déclaration de la structure. */
  source?: ForeignRecordSource
  /** Déclaration : pourquoi la vérification automatique n'a pas abouti. */
  autoCheck?: AutoCheckOutcome
}

export type ForeignRecordSource = 'vies' | 'companies_house' | 'declared'
/**
 * Repli sur la déclaration : fournisseur éteint (`disabled`), injoignable (`unavailable`), numéro inconnu
 * (`not_found`), numéro valide sans raison sociale publiée (`no_name`), aucun fournisseur pour ce pays (`none`),
 * numéro d'une autre nature que celle du fournisseur, par ex. immatriculation sans TVA (`other_id`).
 */
export type AutoCheckOutcome = 'disabled' | 'unavailable' | 'not_found' | 'no_name' | 'none' | 'other_id'

export type CompanyLookupErrorCode =
  /** Ni SIREN ni SIRET valides (longueur ou clé de Luhn). */
  | 'INVALID_NUMBER'
  /** Aucune entreprise (ou aucun établissement) pour ce numéro. */
  | 'NOT_FOUND'
  /** Entreprise cessée ou établissement fermé. */
  | 'INACTIVE'
  /** Quota de l'API atteint : `retryAfterSeconds`. */
  | 'RATE_LIMITED'
  /** API injoignable, en erreur ou réponse illisible. */
  | 'UNAVAILABLE'

export class CompanyLookupError extends Error {
  override name = 'CompanyLookupError'
  constructor(
    readonly code: CompanyLookupErrorCode,
    message: string,
    readonly retryAfterSeconds: number | null = null,
  ) {
    super(message)
  }
}

export interface CompanyRegistry {
  lookup(input: string): Promise<CompanyRecord>
}

export type FetchLike = (input: string, init: RequestInit) => Promise<Response>

export interface CompanyRegistryOptions {
  baseUrl?: string
  fetch?: FetchLike
  now?: () => number
  /** Durée de vie d'une réponse en cache. Défaut : 10 minutes. */
  ttlMs?: number
  /** Entrées gardées au plus. Défaut : 500. */
  maxEntries?: number
  timeoutMs?: number
}

interface GouvEstablishment {
  siret?: string | null
  etat_administratif?: string | null
  adresse?: string | null
  code_postal?: string | null
  libelle_commune?: string | null
}

interface GouvResult {
  siren?: string | null
  nom_complet?: string | null
  nom_raison_sociale?: string | null
  nature_juridique?: string | null
  activite_principale?: string | null
  etat_administratif?: string | null
  statut_diffusion?: string | null
  siege?: GouvEstablishment | null
  matching_etablissements?: GouvEstablishment[] | null
}

const DEFAULT_TTL_MS = 10 * 60 * 1000
const DEFAULT_MAX_ENTRIES = 500
const DEFAULT_TIMEOUT_MS = 8000
const DEFAULT_RETRY_AFTER_S = 5
const MAX_RETRY_AFTER_S = 120

function text(value: unknown): string | null {
  return typeof value === 'string' && value.trim().length > 0 ? value.trim() : null
}

/** `adresse` de l'API contient déjà le code postal et la commune : on garde la voie seule. */
function streetOnly(e: GouvEstablishment): string | null {
  const full = text(e.adresse)
  if (!full) return null
  const suffix = [text(e.code_postal), text(e.libelle_commune)].filter(Boolean).join(' ')
  if (!suffix || !full.endsWith(suffix)) return full
  return full.slice(0, full.length - suffix.length).trim() || full
}

export function parseRetryAfter(value: string | null): number {
  if (value === null || value.trim() === '') return DEFAULT_RETRY_AFTER_S
  const n = Number(value)
  if (Number.isFinite(n) && n >= 0) return Math.min(Math.ceil(n), MAX_RETRY_AFTER_S)
  const date = value ? Date.parse(value) : Number.NaN
  if (Number.isFinite(date)) return Math.min(Math.max(0, Math.ceil((date - Date.now()) / 1000)), MAX_RETRY_AFTER_S)
  return DEFAULT_RETRY_AFTER_S
}

/** Fiche de l'entreprise (ou de l'établissement) désignée, depuis la réponse de l'API. Lève `NOT_FOUND` ou `INACTIVE`. */
export function recordFromResponse(body: unknown, kind: CompanyNumberKind, number: string): CompanyRecord {
  const results = (body as { results?: unknown } | null)?.results
  if (!Array.isArray(results)) throw new CompanyLookupError('UNAVAILABLE', 'réponse du registre illisible')
  const siren = kind === 'siren' ? number : number.slice(0, 9)
  const company = (results as GouvResult[]).find((r) => r?.siren === siren)
  if (!company) throw new CompanyLookupError('NOT_FOUND', `aucune entreprise pour ${number}`)
  if (company.etat_administratif === 'C') throw new CompanyLookupError('INACTIVE', `entreprise ${siren} cessée`)

  let establishment: GouvEstablishment = company.siege ?? {}
  if (kind === 'siret') {
    const match = (company.matching_etablissements ?? []).find((e) => e?.siret === number) ?? (company.siege?.siret === number ? company.siege : undefined)
    if (!match) throw new CompanyLookupError('NOT_FOUND', `aucun établissement ${number}`)
    if (match.etat_administratif === 'F' || match.etat_administratif === 'C') throw new CompanyLookupError('INACTIVE', `établissement ${number} fermé`)
    establishment = match
  }
  const partial = company.statut_diffusion === 'P'
  return {
    siren,
    siret: kind === 'siret' ? number : text(establishment.siret),
    name: text(company.nom_complet) ?? text(company.nom_raison_sociale) ?? siren,
    legalCategory: text(company.nature_juridique),
    activityCode: text(company.activite_principale),
    address: partial ? null : streetOnly(establishment),
    postalCode: text(establishment.code_postal),
    city: text(establishment.libelle_commune),
    partialDiffusion: partial,
  }
}

type Cached = { at: number; value: CompanyRecord } | { at: number; error: CompanyLookupError }

export function createCompanyRegistry(options: CompanyRegistryOptions = {}): CompanyRegistry {
  const baseUrl = (options.baseUrl ?? COMPANY_REGISTRY_DEFAULT_URL).replace(/\/+$/, '')
  const doFetch: FetchLike = options.fetch ?? ((input, init) => fetch(input, init))
  const now = options.now ?? Date.now
  const ttl = options.ttlMs ?? DEFAULT_TTL_MS
  const maxEntries = options.maxEntries ?? DEFAULT_MAX_ENTRIES
  const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS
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

  async function fetchRecord(kind: CompanyNumberKind, number: string): Promise<CompanyRecord> {
    const url = `${baseUrl}/search?q=${encodeURIComponent(number)}&page=1&per_page=5`
    let res: Response
    try {
      res = await doFetch(url, { method: 'GET', headers: { accept: 'application/json' }, signal: AbortSignal.timeout(timeoutMs) })
    } catch (error) {
      throw new CompanyLookupError('UNAVAILABLE', `registre injoignable : ${error instanceof Error ? error.name : 'erreur réseau'}`)
    }
    if (res.status === 429) throw new CompanyLookupError('RATE_LIMITED', 'quota du registre atteint', parseRetryAfter(res.headers.get('retry-after')))
    if (!res.ok) throw new CompanyLookupError('UNAVAILABLE', `registre en erreur (${res.status})`)
    let body: unknown
    try {
      body = await res.json()
    } catch {
      throw new CompanyLookupError('UNAVAILABLE', 'réponse du registre illisible')
    }
    return recordFromResponse(body, kind, number)
  }

  return {
    async lookup(input) {
      const parsed = parseCompanyNumber(input)
      if (!parsed) throw new CompanyLookupError('INVALID_NUMBER', 'numéro SIREN ou SIRET invalide')
      const key = parsed.value
      const hit = cache.get(key)
      if (hit && now() - hit.at < ttl) {
        if ('error' in hit) throw hit.error
        return hit.value
      }
      try {
        const value = await fetchRecord(parsed.kind, parsed.value)
        remember(key, { at: now(), value })
        return value
      } catch (error) {
        // Seules les réponses définitives se gardent : une panne ou un quota se retentent.
        if (error instanceof CompanyLookupError && (error.code === 'NOT_FOUND' || error.code === 'INACTIVE')) remember(key, { at: now(), error })
        throw error
      }
    },
  }
}
