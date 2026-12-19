// Entreprises hors de France (issue #263, ADR 0037) : identifiants par pays, lecture des réponses VIES et
// Companies House (fetch simulé : aucun appel réseau), configuration des fournisseurs, contrat.
import { describe, expect, it } from 'vitest'

import { ConfigError } from '../../server/lib/config-error'
import { CompanyLookupError } from '../../server/lib/onboarding/company-registry'
import { loadForeignOnboardingConfig } from '../../server/lib/onboarding/config'
import { renderContractPdf, type ContractData } from '../../server/lib/onboarding/contract-pdf'
import { COMPANIES_HOUSE_DEFAULT_URL, createForeignRegistry, recordFromCompaniesHouse, recordFromVies, VIES_DEFAULT_URL } from '../../server/lib/onboarding/foreign-registry'
import { parseCountry, parseReviewDecision, validateDeclared } from '../../server/lib/onboarding/service'
import { displayForeignId, foreignIdKind, franceOrCountry, isCountryCode, normalizeDeclaredId, normalizeForeignId, viesCountryCode } from '../../shared/foreign-company'

function json(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json', ...headers } })
}

function syncCode(fn: () => unknown): string {
  try {
    fn()
  } catch (error) {
    if (error instanceof CompanyLookupError) return error.code
    throw error
  }
  throw new Error('erreur attendue')
}

async function lookupError(p: Promise<unknown>): Promise<CompanyLookupError> {
  try {
    await p
  } catch (error) {
    if (error instanceof CompanyLookupError) return error
    throw error
  }
  throw new Error('erreur attendue')
}

describe('identifiants hors de France', () => {
  it('pays : codes ISO connus seulement', () => {
    for (const ok of ['DE', 'GB', 'US', 'CH', 'FR', 'JP', 'ZW']) expect(isCountryCode(ok), ok).toBe(true)
    for (const bad of ['EU', 'ZZ', 'XK', 'UK', 'de', 'DEU', '', null, 12]) expect(isCountryCode(bad), String(bad)).toBe(false)
    expect(parseCountry(undefined)).toBe('FR')
    expect(parseCountry(' gb ')).toBe('GB')
  })
  it('départements d’outre-mer : parcours de la France, absents de la liste des pays', () => {
    for (const drom of ['GP', 'MQ', 'GF', 'RE', 'YT']) {
      expect(isCountryCode(drom), drom).toBe(false)
      expect(franceOrCountry(drom)).toBe('FR')
      expect(parseCountry(drom.toLowerCase())).toBe('FR')
    }
    // Collectivités d'outre-mer : couverture SIRENE non vérifiée, elles restent des pays (déclaration).
    expect(parseCountry('NC')).toBe('NC')
    expect(parseCountry('PM')).toBe('PM')
  })
  it('identifiant déclaré : forme du pays, sinon numéro d’immatriculation libre (aucune impasse)', () => {
    expect(normalizeDeclaredId('DE', 'DE123456789')).toEqual({ kind: 'vat', value: '123456789' })
    // Une saisie qui a la forme d'une TVA part à VIES (refusée : déclarée « not_found ») ; une autre forme est une immatriculation.
    expect(normalizeDeclaredId('DE', 'HRB 12345')).toEqual({ kind: 'vat', value: 'HRB12345' })
    expect(normalizeDeclaredId('DE', 'HRB 12345/B')).toEqual({ kind: 'registration', value: 'HRB 12345/B' })
    expect(normalizeDeclaredId('GB', '6')).toEqual({ kind: 'gb_company', value: '00000006' })
    expect(normalizeDeclaredId('GB', 'LP001234X')).toEqual({ kind: 'registration', value: 'LP001234X' })
    expect(normalizeDeclaredId('US', 'x')).toBeNull()
  })
  it('nature de l’identifiant par pays ; Grèce = EL dans VIES', () => {
    expect([foreignIdKind('DE'), foreignIdKind('GR'), foreignIdKind('GB'), foreignIdKind('US'), foreignIdKind('CH')]).toEqual(['vat', 'vat', 'gb_company', 'registration', 'registration'])
    expect(viesCountryCode('GR')).toBe('EL')
    expect(displayForeignId('GR', 'vat', '123456789')).toBe('EL123456789')
  })
  it('TVA : séparateurs et préfixe pays retirés, forme contrôlée', () => {
    expect(normalizeForeignId('DE', 'de 123.456-789')).toBe('123456789')
    expect(normalizeForeignId('GR', 'EL 094014201')).toBe('094014201')
    expect(normalizeForeignId('IE', 'IE6388047V')).toBe('6388047V')
    expect(normalizeForeignId('DE', 'ABC')).toBeNull()
    expect(normalizeForeignId('DE', 'DE')).toBeNull()
    expect(normalizeForeignId('DE', '<script>')).toBeNull()
  })
  it('Companies House : 8 caractères, chiffres complétés, préfixes à deux lettres', () => {
    expect(normalizeForeignId('GB', '6')).toBe('00000006')
    expect(normalizeForeignId('GB', 'sc 123456')).toBe('SC123456')
    expect(normalizeForeignId('GB', '123456789')).toBeNull()
    expect(normalizeForeignId('GB', 'S1234567')).toBeNull()
  })
  it('numéro d’immatriculation libre : lettres, chiffres, / . - et espaces', () => {
    expect(normalizeForeignId('US', ' de-7654321 ')).toBe('DE-7654321')
    expect(normalizeForeignId('CH', 'CHE-123.456.789')).toBe('CHE-123.456.789')
    expect(normalizeForeignId('US', '1')).toBeNull()
    expect(normalizeForeignId('US', 'a<b')).toBeNull()
    expect(normalizeForeignId('US', 'x'.repeat(41))).toBeNull()
  })
  it('déclaration validée ; revue : motif obligatoire au refus', () => {
    expect(validateDeclared('US', { name: '  Acme   Inc ', number: 'de-1', address: '1 Market St', city: 'Wilmington' })).toEqual({ name: 'Acme Inc', idKind: 'registration', companyId: 'DE-1', address: '1 Market St', postalCode: null, city: 'Wilmington' })
    expect(() => validateDeclared('US', { name: 'Acme', number: 'de-1', address: '1 Market St' })).toThrow(/city/)
    expect(() => validateDeclared('US', { name: 'Acme\u0007', number: 'de-1', address: 'a', city: 'b' })).toThrow(/name/)
    expect(parseReviewDecision('approve', '')).toEqual({ decision: 'approve', note: null })
    expect(() => parseReviewDecision('reject', '  ')).toThrow(/motif/)
    expect(() => parseReviewDecision('maybe', 'x')).toThrow()
  })
})

describe('VIES', () => {
  it('valide avec nom et adresse ; « --- » lu comme absent', () => {
    expect(recordFromVies({ valid: true, name: 'ACME GMBH', address: 'HAUPTSTR. 1\n10115 BERLIN' }, 'DE', '123456789')).toMatchObject({ name: 'ACME GMBH', address: 'HAUPTSTR. 1, 10115 BERLIN', country: 'DE', idKind: 'vat', companyId: '123456789', source: 'vies', siren: '' })
    expect(recordFromVies({ valid: true, name: '---', address: '---' }, 'DE', '123456789')).toMatchObject({ name: '', address: null })
  })
  it('invalide : NOT_FOUND ; erreurs de service : INVALID_NUMBER, RATE_LIMITED, UNAVAILABLE', async () => {
    expect(syncCode(() => recordFromVies({ valid: false }, 'DE', '1'))).toBe('NOT_FOUND')
    expect(syncCode(() => recordFromVies({ actionSucceed: false, errorWrappers: [{ error: 'INVALID_INPUT' }] }, 'DE', '1'))).toBe('INVALID_NUMBER')
    expect(syncCode(() => recordFromVies({ errorWrappers: [{ error: 'MS_MAX_CONCURRENT_REQ' }] }, 'DE', '1'))).toBe('RATE_LIMITED')
    expect(syncCode(() => recordFromVies({ errorWrappers: [{ error: 'MS_UNAVAILABLE' }] }, 'DE', '1'))).toBe('UNAVAILABLE')
    expect(syncCode(() => recordFromVies('pas du json', 'DE', '1'))).toBe('UNAVAILABLE')
  })
  it('requête exacte (EL pour la Grèce), cache par pays et numéro, aucune requête pour un pays sans fournisseur', async () => {
    const calls: { url: string; body: unknown }[] = []
    const registry = createForeignRegistry({
      vies: { baseUrl: `${VIES_DEFAULT_URL}/` },
      fetch: async (url, init) => {
        calls.push({ url, body: JSON.parse(String(init.body)) })
        return json(200, { valid: true, name: 'ETAIRIA AE', address: 'ATHINA' })
      },
    })
    expect(registry.providerFor('GR')).toBe('vies')
    expect(registry.providerFor('GB')).toBeNull()
    expect(registry.providerFor('US')).toBeNull()
    await registry.lookup('GR', 'EL094014201')
    await registry.lookup('GR', '094 014 201')
    expect(calls).toEqual([{ url: `${VIES_DEFAULT_URL}/check-vat-number`, body: { countryCode: 'EL', vatNumber: '094014201' } }])
    expect((await lookupError(registry.lookup('US', '1234'))).code).toBe('UNAVAILABLE')
    expect((await lookupError(registry.lookup('DE', 'ABC'))).code).toBe('INVALID_NUMBER')
    expect(calls).toHaveLength(1)
  })
  it('panne réseau et 429 : UNAVAILABLE et RATE_LIMITED, non gardés en cache', async () => {
    let n = 0
    const registry = createForeignRegistry({
      vies: { baseUrl: VIES_DEFAULT_URL },
      fetch: async () => {
        n += 1
        if (n === 1) throw new TypeError('fetch failed')
        return json(429, {}, { 'retry-after': '12' })
      },
    })
    expect((await lookupError(registry.lookup('DE', '123456789'))).code).toBe('UNAVAILABLE')
    const limited = await lookupError(registry.lookup('DE', '123456789'))
    expect([limited.code, limited.retryAfterSeconds]).toEqual(['RATE_LIMITED', 12])
  })
})

describe('Companies House', () => {
  const profile = {
    company_name: 'ACME LTD',
    company_number: '00000006',
    company_status: 'active',
    type: 'ltd',
    sic_codes: ['62020'],
    registered_office_address: { address_line_1: '1 High Street', address_line_2: 'Floor 2', locality: 'London', postal_code: 'EC1A 1AA' },
  }
  it('profil actif lu ; dissoute : INACTIVE ; illisible : UNAVAILABLE', () => {
    expect(recordFromCompaniesHouse(profile, '00000006')).toMatchObject({ name: 'ACME LTD', companyId: '00000006', country: 'GB', idKind: 'gb_company', legalCategory: 'ltd', activityCode: '62020', address: '1 High Street, Floor 2', postalCode: 'EC1A 1AA', city: 'London', source: 'companies_house' })
    expect(syncCode(() => recordFromCompaniesHouse({ ...profile, company_status: 'dissolved' }, '00000006'))).toBe('INACTIVE')
    expect(syncCode(() => recordFromCompaniesHouse({}, '00000006'))).toBe('UNAVAILABLE')
  })
  it('clé en HTTP Basic (clé:), 404 NOT_FOUND, 401 UNAVAILABLE sans la clé dans le message', async () => {
    const seen: { url: string; authorization: string | null }[] = []
    let status = 200
    const registry = createForeignRegistry({
      companiesHouse: { baseUrl: COMPANIES_HOUSE_DEFAULT_URL, apiKey: 'cle-secrete-de-test' },
      fetch: async (url, init) => {
        seen.push({ url, authorization: new Headers(init.headers).get('authorization') })
        return status === 200 ? json(200, profile) : json(status, { errors: [{ error: 'x' }] })
      },
    })
    expect(registry.providerFor('GB')).toBe('companies_house')
    expect(registry.providerFor('DE')).toBeNull()
    expect((await registry.lookup('GB', '6')).name).toBe('ACME LTD')
    expect(seen[0]).toEqual({ url: `${COMPANIES_HOUSE_DEFAULT_URL}/company/00000006`, authorization: `Basic ${Buffer.from('cle-secrete-de-test:').toString('base64')}` })
    status = 404
    expect((await lookupError(registry.lookup('GB', 'SC123456'))).code).toBe('NOT_FOUND')
    status = 401
    const denied = await lookupError(registry.lookup('GB', 'NI123456'))
    expect(denied.code).toBe('UNAVAILABLE')
    expect(denied.message).not.toContain('cle-secrete')
  })
})

describe('configuration des fournisseurs hors de France', () => {
  it('tout éteint par défaut', () => {
    expect(loadForeignOnboardingConfig({})).toEqual({ vies: null, companiesHouse: null, contractEnabled: false })
  })
  it('VIES par drapeau, Companies House par clé, contrat hors France par drapeau ; URL en https', () => {
    expect(loadForeignOnboardingConfig({ RMM_COMPANY_VIES_ENABLED: 'true', RMM_COMPANY_UK_API_KEY: 'abcdefgh12', RMM_ONBOARDING_FOREIGN_CONTRACT_ENABLED: 'true' })).toEqual({
      vies: { baseUrl: VIES_DEFAULT_URL },
      companiesHouse: { baseUrl: COMPANIES_HOUSE_DEFAULT_URL, apiKey: 'abcdefgh12' },
      contractEnabled: true,
    })
    expect(loadForeignOnboardingConfig({ RMM_COMPANY_VIES_ENABLED: 'true', RMM_COMPANY_VIES_URL: 'https://vies.example.test/' }).vies).toEqual({ baseUrl: 'https://vies.example.test' })
    // URL posée sans drapeau : VIES reste éteint.
    expect(loadForeignOnboardingConfig({ RMM_COMPANY_VIES_URL: 'https://vies.example.test' }).vies).toBeNull()
    expect(() => loadForeignOnboardingConfig({ RMM_COMPANY_VIES_ENABLED: 'true', RMM_COMPANY_VIES_URL: 'http://vies.example.test' })).toThrow(ConfigError)
    expect(() => loadForeignOnboardingConfig({ RMM_COMPANY_UK_API_KEY: 'abcdefgh12', RMM_COMPANY_UK_URL: 'http://x.test' })).toThrow(ConfigError)
    expect(() => loadForeignOnboardingConfig({ RMM_COMPANY_VIES_ENABLED: 'oui' })).toThrow(ConfigError)
    expect(() => loadForeignOnboardingConfig({ RMM_ONBOARDING_FOREIGN_CONTRACT_ENABLED: '1' })).toThrow(ConfigError)
  })
  it('clé illisible refusée, sans la recopier dans le message', () => {
    try {
      loadForeignOnboardingConfig({ RMM_COMPANY_UK_API_KEY: 'court' })
      throw new Error('erreur attendue')
    } catch (error) {
      expect(error).toBeInstanceOf(ConfigError)
      expect((error as Error).message).not.toContain('court')
    }
  })
})

describe('contrat d’une structure hors de France', () => {
  const contract: ContractData = {
    locale: 'en',
    serviceUrl: 'https://console.example.test',
    company: { name: 'ACME LTD', siren: '', siret: null, address: '1 High Street', postalCode: 'EC1A 1AA', city: 'London', activityCode: '62020', country: 'GB', idKind: 'gb_company', companyId: '00000006' },
    usage: 'internal',
    signer: { firstName: 'Jane', lastName: 'Doe', email: 'jane@example.test', title: 'Director' },
    onboardingId: 'onb_0123456789abcdef01234567',
    date: new Date('2026-12-19T10:00:00Z'),
  }
  it.each(['fr', 'en'] as const)('se génère en %s avec le pays et l’identifiant, différent du contrat français', async (locale) => {
    const foreign = await renderContractPdf({ ...contract, locale })
    expect(Buffer.from(foreign.pdf.subarray(0, 5)).toString()).toBe('%PDF-')
    const french = await renderContractPdf({ ...contract, locale, company: { ...contract.company, siren: '552032534', country: undefined, idKind: undefined, companyId: undefined } })
    expect(Buffer.from(foreign.pdf).equals(Buffer.from(french.pdf))).toBe(false)
  })
})
