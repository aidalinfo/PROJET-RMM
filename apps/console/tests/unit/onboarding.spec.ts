// Onboarding d'une structure (issue #253) : numéros SIREN/SIRET (clé de Luhn), lecture du registre
// (recherche-entreprises.api.gouv.fr simulée : cache, quota, erreurs), adaptateur Openapi eSignature (corps
// envoyé, enveloppe, états, reprises, jeton jamais divulgué, secret de callback), PDF du contrat et
// configuration.
import { PDFDocument } from 'pdf-lib'
import { describe, expect, it } from 'vitest'

import { isValidSiren, isValidSiret, normalizeCompanyNumber, parseCompanyNumber } from '../../shared/company-number'
import { ConfigError, loadConfig } from '../../server/lib/config'
import { CompanyLookupError, createCompanyRegistry, parseRetryAfter, recordFromResponse } from '../../server/lib/onboarding/company-registry'
import { isUnavailable, loadOnboardingConfig } from '../../server/lib/onboarding/config'
import { CONTRACT_TEMPLATE_VERSION, renderContractPdf, SIGNATURE_BOX, type ContractData } from '../../server/lib/onboarding/contract-pdf'
import { callbackRequestId, createFakeESignProvider, createOpenapiESignProvider, ESignError, isClearRefusal, OPENAPI_CALLBACK_SECRET_HEADER, openapiStatus, verifyCallbackSecret, type ESignCreateInput } from '../../server/lib/onboarding/esign'
import { createRateLimiter } from '../../server/lib/rate-limit'
import { parseUsage, validateSigner } from '../../server/lib/onboarding/service'
import { organizationSlug } from '../../server/lib/organization-slug'

// SIREN réels publiés (annuaire des entreprises) : Danone 552032534, La Poste 356000000.
const DANONE = '552032534'

describe('SIREN et SIRET', () => {
  it('clé de Luhn', () => {
    expect(isValidSiren(DANONE)).toBe(true)
    expect(isValidSiren('552032535')).toBe(false)
    expect(isValidSiren('55203253')).toBe(false)
    expect(isValidSiren('55203253a')).toBe(false)
    expect(isValidSiret('55203253400646')).toBe(true)
    expect(isValidSiret('55203253400647')).toBe(false)
  })
  it('séparateurs retirés, lettres gardées (et refusées)', () => {
    expect(normalizeCompanyNumber('552 032 534')).toBe(DANONE)
    expect(normalizeCompanyNumber('552.032-534')).toBe(DANONE)
    expect(normalizeCompanyNumber('552\u202f032\u00a0534')).toBe(DANONE)
    expect(parseCompanyNumber('552 032 534')).toEqual({ kind: 'siren', value: DANONE })
    expect(parseCompanyNumber('552 032 534 00646')).toEqual({ kind: 'siret', value: '55203253400646' })
    expect(parseCompanyNumber('552032534x')).toBeNull()
  })
  it('exception INSEE des établissements de La Poste : somme des chiffres multiple de 5', () => {
    expect(isValidSiren('356000000')).toBe(true)
    expect(isValidSiret('35600000000001')).toBe(true) // somme 15
    expect(isValidSiret('35600000000002')).toBe(false) // somme 16
  })
})

function jsonResponse(body: unknown, status = 200, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json', ...headers } })
}

const gouvCompany = {
  siren: DANONE,
  nom_complet: 'DANONE',
  nom_raison_sociale: 'DANONE',
  nature_juridique: '5599',
  activite_principale: '70.10Z',
  etat_administratif: 'A',
  statut_diffusion: 'O',
  siege: { siret: '55203253400646', adresse: '17 BOULEVARD HAUSSMANN 75009 PARIS', code_postal: '75009', libelle_commune: 'PARIS', etat_administratif: 'A' },
  matching_etablissements: [{ siret: '55203253400646', adresse: '17 BOULEVARD HAUSSMANN 75009 PARIS', code_postal: '75009', libelle_commune: 'PARIS', etat_administratif: 'A' }],
}

describe('registre des entreprises', () => {
  it('fiche du siège pour un SIREN, voie seule', () => {
    const r = recordFromResponse({ results: [gouvCompany] }, 'siren', DANONE)
    expect(r).toEqual({ siren: DANONE, siret: '55203253400646', name: 'DANONE', legalCategory: '5599', activityCode: '70.10Z', address: '17 BOULEVARD HAUSSMANN', postalCode: '75009', city: 'PARIS', partialDiffusion: false })
  })
  it("SIRET : l'établissement désigné, refusé s'il est fermé ou absent", () => {
    expect(recordFromResponse({ results: [gouvCompany] }, 'siret', '55203253400646').siret).toBe('55203253400646')
    const closed = { ...gouvCompany, matching_etablissements: [{ ...gouvCompany.matching_etablissements[0], etat_administratif: 'F' }] }
    expect(() => recordFromResponse({ results: [closed] }, 'siret', '55203253400646')).toThrow(expect.objectContaining({ code: 'INACTIVE' }))
    expect(() => recordFromResponse({ results: [{ ...gouvCompany, matching_etablissements: [] }] }, 'siret', '55203253499999')).toThrow(expect.objectContaining({ code: 'NOT_FOUND' }))
  })
  it('entreprise cessée, absente, diffusion partielle', () => {
    expect(() => recordFromResponse({ results: [{ ...gouvCompany, etat_administratif: 'C' }] }, 'siren', DANONE)).toThrow(expect.objectContaining({ code: 'INACTIVE' }))
    expect(() => recordFromResponse({ results: [] }, 'siren', DANONE)).toThrow(expect.objectContaining({ code: 'NOT_FOUND' }))
    expect(() => recordFromResponse({ results: [{ ...gouvCompany, siren: '356000000' }] }, 'siren', DANONE)).toThrow(expect.objectContaining({ code: 'NOT_FOUND' }))
    const partial = recordFromResponse({ results: [{ ...gouvCompany, statut_diffusion: 'P' }] }, 'siren', DANONE)
    expect([partial.partialDiffusion, partial.address]).toEqual([true, null])
    expect(() => recordFromResponse({ nope: 1 }, 'siren', DANONE)).toThrow(expect.objectContaining({ code: 'UNAVAILABLE' }))
  })
  it('numéro invalide refusé sans appel réseau', async () => {
    let calls = 0
    const registry = createCompanyRegistry({ fetch: async () => (calls++, jsonResponse({ results: [] })) })
    await expect(registry.lookup('552032535')).rejects.toMatchObject({ code: 'INVALID_NUMBER' })
    expect(calls).toBe(0)
  })
  it('URL appelée, cache court des réponses définitives, rien gardé pour une panne', async () => {
    const urls: string[] = []
    let t = 0
    let mode: 'ok' | 'down' = 'ok'
    const registry = createCompanyRegistry({
      baseUrl: 'https://registre.example.test/',
      now: () => t,
      ttlMs: 1000,
      fetch: async (url) => {
        urls.push(url)
        if (mode === 'down') return new Response('oops', { status: 502 })
        return jsonResponse({ results: url.includes('356000000') ? [] : [gouvCompany] })
      },
    })
    expect((await registry.lookup('552 032 534')).name).toBe('DANONE')
    expect(urls[0]).toBe(`https://registre.example.test/search?q=${DANONE}&page=1&per_page=5`)
    await registry.lookup(DANONE)
    expect(urls).toHaveLength(1)
    await expect(registry.lookup('356000000')).rejects.toBeInstanceOf(CompanyLookupError)
    await expect(registry.lookup('356000000')).rejects.toMatchObject({ code: 'NOT_FOUND' })
    expect(urls).toHaveLength(2)
    t = 2000
    mode = 'down'
    await expect(registry.lookup(DANONE)).rejects.toMatchObject({ code: 'UNAVAILABLE' })
    await expect(registry.lookup(DANONE)).rejects.toMatchObject({ code: 'UNAVAILABLE' })
    expect(urls).toHaveLength(4)
  })
  it('quota : 429 avec Retry-After, borné', async () => {
    const registry = createCompanyRegistry({ fetch: async () => jsonResponse({}, 429, { 'retry-after': '3' }) })
    await expect(registry.lookup(DANONE)).rejects.toMatchObject({ code: 'RATE_LIMITED', retryAfterSeconds: 3 })
    expect(parseRetryAfter(null)).toBe(5)
    expect(parseRetryAfter('9999')).toBe(120)
  })
  it('panne réseau', async () => {
    const registry = createCompanyRegistry({
      fetch: async () => {
        throw new TypeError('fetch failed')
      },
    })
    await expect(registry.lookup(DANONE)).rejects.toMatchObject({ code: 'UNAVAILABLE' })
  })
})

const TOKEN = 'jeton-secret-openapi-0123456789'
const input: ESignCreateInput = {
  title: 'DANONE — contrat',
  document: { name: 'contrat.pdf', pdf: new TextEncoder().encode('%PDF-1.7 test') },
  signer: { firstName: 'Anne', lastName: 'Durand', email: 'anne@example.test', locale: 'fr' },
  placement: { page: 2, x: 56.4, y: 700.6 },
  externalId: 'onb_0123',
}

function openapiFake(handler: (url: string, init: RequestInit) => Response | Promise<Response>) {
  const calls: { url: string; init: RequestInit }[] = []
  const provider = createOpenapiESignProvider({
    baseUrl: 'https://test.esignature.openapi.com/',
    token: TOKEN,
    callback: { url: 'https://console.example.test/api/public/esign/openapi', secret: 's'.repeat(32) },
    completeUrl: 'https://console.example.test/onboarding',
    sleep: async () => {},
    fetch: async (url, init) => {
      calls.push({ url, init })
      return handler(url, init)
    },
  })
  return { provider, calls }
}

describe('Openapi eSignature', () => {
  it('POST /EU-SES : un signataire, OTP par e-mail, champ arrondi, callback avec secret, jeton en Bearer', async () => {
    const { provider, calls } = openapiFake(() => jsonResponse({ data: { id: 'req-1', state: 'WAIT_VALIDATION', signers: [{ id: 's-1' }] }, success: true, message: '', error: null }))
    expect(await provider.createRequest(input)).toEqual({ requestId: 'req-1' })
    expect(calls[0]?.url).toBe('https://test.esignature.openapi.com/EU-SES')
    expect((calls[0]?.init.headers as Record<string, string>).authorization).toBe(`Bearer ${TOKEN}`)
    const body = JSON.parse(String(calls[0]?.init.body))
    expect(body.signers).toEqual([{ name: 'Anne', surname: 'Durand', email: 'anne@example.test', authentication: ['email'], language: 'fr', signatures: [{ page: 2, x: 56, y: 701 }] }])
    expect(body.inputDocuments).toEqual([{ sourceType: 'base64', payload: Buffer.from('%PDF-1.7 test').toString('base64') }])
    expect(body.options.ui).toEqual({ completeUrl: 'https://console.example.test/onboarding' })
    expect(body.callback).toEqual({ method: 'JSON', url: 'https://console.example.test/api/public/esign/openapi', retry: 3, headers: { [OPENAPI_CALLBACK_SECRET_HEADER]: 's'.repeat(32) }, custom: { externalId: 'onb_0123' } })
  })
  it('la création (facturée) n’est jamais rejouée ; une lecture l’est ; le jeton ne sort jamais', async () => {
    const post = openapiFake(() => new Response(`erreur ${TOKEN}`, { status: 503 }))
    const error = await post.provider.createRequest(input).catch((e: unknown) => e)
    expect(error).toBeInstanceOf(ESignError)
    expect((error as ESignError).code).toBe('PROVIDER_UNAVAILABLE')
    expect((error as Error).message).not.toContain(TOKEN)
    expect(post.calls).toHaveLength(1)

    let n = 0
    const get = openapiFake(() => (++n < 3 ? new Response('busy', { status: 503 }) : jsonResponse({ success: true, data: { id: 'req-1', state: 'WAIT_SIGN', signers: [{ id: 's', state: 'NEW', url: 'https://sign.example.test/x' }] } })))
    expect(await get.provider.getStatus('req-1')).toEqual({ state: 'pending', providerState: 'WAIT_SIGN', signingUrl: 'https://sign.example.test/x' })
    expect(get.calls).toHaveLength(3)

    const rejected = openapiFake(() => new Response('{"error":"bad"}', { status: 400 }))
    await expect(rejected.provider.createRequest(input)).rejects.toMatchObject({ code: 'PROVIDER_REJECTED' })
  })
  it('refus clair de la création (#320) : seulement les statuts qui excluent toute demande créée', async () => {
    const failure = async (handler: () => Response) => openapiFake(handler).provider.createRequest(input).catch((e: unknown) => e)
    for (const status of [400, 401, 422]) expect(isClearRefusal(await failure(() => new Response('non', { status }))), String(status)).toBe(true)
    for (const status of [408, 409, 429, 500, 503]) expect(isClearRefusal(await failure(() => new Response('?', { status }))), String(status)).toBe(false)
    expect(isClearRefusal(await failure(() => new Response('illisible', { status: 200 })))).toBe(false)
    expect(
      isClearRefusal(
        await failure(() => {
          throw new Error('délai dépassé')
        }),
      ),
    ).toBe(false)
  })
  it('limiteur : une place rendue est de nouveau disponible, et elle seule', () => {
    const limiter = createRateLimiter(2, 1_000)
    expect([limiter.hit('a', 1), limiter.hit('a', 2)]).toEqual([null, null])
    limiter.release('a', 2)
    limiter.release('a', 99)
    limiter.release('inconnu', 1)
    expect(limiter.hit('a', 3)).toBeNull()
    expect(limiter.hit('a', 4)).not.toBeNull()
  })
  it('états : terminé, refusé (signataire ou demande), erreur ; lien seulement en cours', () => {
    expect(openapiStatus({ id: 'r', state: 'DONE', signers: [{ state: 'DONE', url: 'https://x' }] })).toEqual({ state: 'signed', providerState: 'DONE', signingUrl: null })
    expect(openapiStatus({ id: 'r', state: 'WAIT_SIGN', signers: [{ state: 'CANCELLED' }] }).state).toBe('declined')
    expect(openapiStatus({ id: 'r', state: 'CANCELLED' }).state).toBe('declined')
    expect(openapiStatus({ id: 'r', state: 'ERROR' }).state).toBe('failed')
    expect(openapiStatus({ id: 'r', state: 'WAIT_SIGN', signers: [{ state: 'NEW', url: 'http://pas-https' }] }).signingUrl).toBeNull()
  })
  it('documents : seulement une demande terminée, et un vrai PDF', async () => {
    const pending = openapiFake(() => jsonResponse({ success: true, data: { id: 'req-1', state: 'WAIT_SIGN' } }))
    await expect(pending.provider.downloadSigned('req-1')).rejects.toMatchObject({ code: 'NOT_COMPLETED' })
    const done = openapiFake((url) => (url.endsWith('/detail') ? jsonResponse({ success: true, data: { id: 'req-1', state: 'DONE' } }) : new Response('%PDF-1.7 signé', { status: 200 })))
    expect(Buffer.from(await done.provider.downloadSigned('req-1')).toString()).toBe('%PDF-1.7 signé')
    expect(done.calls.at(-1)?.url).toBe('https://test.esignature.openapi.com/signatures/req-1/signedDocument')
    const html = openapiFake((url) => (url.endsWith('/detail') ? jsonResponse({ success: true, data: { id: 'req-1', state: 'DONE' } }) : new Response('<html>', { status: 200 })))
    await expect(html.provider.downloadAudit('req-1')).rejects.toMatchObject({ code: 'INVALID_RESPONSE' })
    const other = openapiFake(() => jsonResponse({ success: true, data: { id: 'autre', state: 'DONE' } }))
    await expect(other.provider.getStatus('req-1')).rejects.toMatchObject({ code: 'INVALID_RESPONSE' })
  })
  it('annulation : DELETE puis état RELU ; jamais tenue pour faite sur la seule réponse du DELETE', async () => {
    let state = 'WAIT_SIGN'
    const ok = openapiFake((url, init) => {
      if (init.method === 'DELETE') {
        state = 'CANCELLED'
        return new Response('{}', { status: 200 })
      }
      return jsonResponse({ success: true, data: { id: 'req-1', state } })
    })
    await ok.provider.cancelRequest('req-1')
    expect(ok.calls.map((c) => `${c.init.method} ${c.url.replace('https://test.esignature.openapi.com', '')}`)).toEqual(['GET /signatures/req-1/detail', 'DELETE /signatures/req-1', 'GET /signatures/req-1/detail'])
    // Déjà annulée : rien n'est rappelé.
    const again = openapiFake(() => jsonResponse({ success: true, data: { id: 'req-1', state: 'CANCELLED' } }))
    await again.provider.cancelRequest('req-1')
    expect(again.calls).toHaveLength(1)
    // Déjà signée : refus, aucun DELETE.
    const signed = openapiFake(() => jsonResponse({ success: true, data: { id: 'req-1', state: 'DONE' } }))
    await expect(signed.provider.cancelRequest('req-1')).rejects.toMatchObject({ code: 'NOT_CANCELLABLE' })
    expect(signed.calls.some((c) => c.init.method === 'DELETE')).toBe(false)
    // DELETE accepté mais l'état relu n'a pas changé : pas de confirmation.
    const liar = openapiFake((url, init) => (init.method === 'DELETE' ? new Response('{}', { status: 200 }) : jsonResponse({ success: true, data: { id: 'req-1', state: 'WAIT_SIGN' } })))
    await expect(liar.provider.cancelRequest('req-1')).rejects.toMatchObject({ code: 'NOT_CANCELLABLE' })
    // Opération absente chez le prestataire : annulation non prise en charge (repli sûr côté service).
    const absent = openapiFake((url, init) => (init.method === 'DELETE' ? new Response('no', { status: 405 }) : jsonResponse({ success: true, data: { id: 'req-1', state: 'WAIT_SIGN' } })))
    await expect(absent.provider.cancelRequest('req-1')).rejects.toMatchObject({ code: 'CANCEL_UNSUPPORTED' })
    // Le DELETE n'est jamais rejoué.
    const down = openapiFake((url, init) => (init.method === 'DELETE' ? new Response('boom', { status: 503 }) : jsonResponse({ success: true, data: { id: 'req-1', state: 'WAIT_SIGN' } })))
    await expect(down.provider.cancelRequest('req-1')).rejects.toMatchObject({ code: 'PROVIDER_UNAVAILABLE' })
    expect(down.calls.filter((c) => c.init.method === 'DELETE')).toHaveLength(1)
  })
  it('callback : secret comparé en temps constant, identifiant seul retenu du corps', () => {
    const secret = 'x'.repeat(40)
    expect(verifyCallbackSecret(secret, secret)).toBe(true)
    expect(verifyCallbackSecret('y'.repeat(40), secret)).toBe(false)
    expect(verifyCallbackSecret(undefined, secret)).toBe(false)
    expect(verifyCallbackSecret(secret, '')).toBe(false)
    expect(callbackRequestId({ data: { id: 'abc-123', state: 'DONE' } })).toBe('abc-123')
    expect(callbackRequestId({ success: true, data: { id: '../x' } })).toBeNull()
    expect(callbackRequestId(null)).toBeNull()
  })
  it('adaptateur factice : cycle et panne simulée', async () => {
    const fake = createFakeESignProvider()
    const { requestId } = await fake.createRequest(input)
    expect((await fake.getStatus(requestId)).signingUrl).toMatch(/^https:\/\//)
    await expect(fake.downloadSigned(requestId)).rejects.toMatchObject({ code: 'NOT_COMPLETED' })
    fake.settle(requestId, 'signed')
    expect((await fake.getStatus(requestId)).state).toBe('signed')
    fake.failNextCreate(new ESignError('PROVIDER_UNAVAILABLE', 'panne'))
    await expect(fake.createRequest(input)).rejects.toMatchObject({ code: 'PROVIDER_UNAVAILABLE' })
  })
  it('adaptateur factice en aperçu : signé seul après le délai, sans page de signature', async () => {
    let t = 1_000
    const fake = createFakeESignProvider({ autoSignAfterMs: 15_000, now: () => t })
    const { requestId } = await fake.createRequest(input)
    expect(await fake.getStatus(requestId)).toMatchObject({ state: 'pending', signingUrl: null })
    t += 15_000
    expect((await fake.getStatus(requestId)).state).toBe('signed')
    expect(new TextDecoder().decode(await fake.downloadSigned(requestId))).toMatch(/^%PDF-/)
    // Console redémarrée : l'état en mémoire est perdu, la demande est tenue pour signée.
    expect((await fake.getStatus('fake-perdu')).state).toBe('signed')
  })
})

const contract: ContractData = {
  locale: 'fr',
  serviceUrl: 'https://console.example.test',
  company: { name: 'Société d’essai « Œuvre » SAS', siren: DANONE, siret: '55203253400646', address: '17 BOULEVARD HAUSSMANN', postalCode: '75009', city: 'PARIS', activityCode: '70.10Z' },
  usage: 'msp',
  signer: { firstName: 'Anne-Lise', lastName: 'Dürand', email: 'anne@example.test', title: 'Présidente' },
  onboardingId: 'onb_0123456789abcdef01234567',
  date: new Date('2026-12-18T10:00:00Z'),
}

describe('PDF du contrat (brouillon)', () => {
  it.each(['fr', 'en'] as const)('se génère en %s, champ de signature sur la dernière page, dans la page', async (locale) => {
    const out = await renderContractPdf({ ...contract, locale })
    expect(Buffer.from(out.pdf.subarray(0, 5)).toString()).toBe('%PDF-')
    const doc = await PDFDocument.load(out.pdf)
    expect(doc.getPageCount()).toBe(out.pageCount)
    expect(out.placement.page).toBe(out.pageCount)
    const { width, height } = doc.getPage(out.placement.page - 1).getSize()
    expect(out.placement.x + SIGNATURE_BOX.width).toBeLessThanOrEqual(width)
    expect(out.placement.y + SIGNATURE_BOX.height).toBeLessThanOrEqual(height)
    expect(out.placement.y).toBeGreaterThan(0)
  })
  it('caractères hors WinAnsi (espace fine insécable, emoji) remplacés, sans erreur ; résultat stable', async () => {
    const odd = { ...contract, company: { ...contract.company, name: 'Café\u202fdes 🚀 Arts' } }
    const a = await renderContractPdf(odd)
    const b = await renderContractPdf(odd)
    expect(Buffer.from(a.pdf).equals(Buffer.from(b.pdf))).toBe(true)
    expect(CONTRACT_TEMPLATE_VERSION).toMatch(/brouillon/)
  })
  it('un nom très long reste dans la page (retour à la ligne)', async () => {
    const long = { ...contract, company: { ...contract.company, name: 'Groupement '.repeat(40) } }
    const out = await renderContractPdf(long)
    expect(out.pageCount).toBeGreaterThanOrEqual(1)
  })
})

describe('règles du service', () => {
  it('signataire validé et normalisé', () => {
    expect(validateSigner({ firstName: ' Anne-Lise ', lastName: "D'Urand", email: 'Anne@Example.TEST', title: '' })).toEqual({ firstName: 'Anne-Lise', lastName: "D'Urand", email: 'anne@example.test', title: null })
    for (const bad of [{}, { firstName: 'A', lastName: 'B', email: 'pas-une-adresse' }, { firstName: '<b>', lastName: 'B', email: 'a@b.fr' }, { firstName: 'A', lastName: 'B', email: 'a@b.fr', title: 'x'.repeat(81) }]) {
      expect(() => validateSigner(bad), JSON.stringify(bad)).toThrow(expect.objectContaining({ code: 'INVALID_INPUT' }))
    }
  })
  it('usage : interne ou MSP seulement', () => {
    expect(parseUsage('internal')).toBe('internal')
    expect(parseUsage('msp')).toBe('msp')
    expect(() => parseUsage('internal-free')).toThrow(expect.objectContaining({ code: 'INVALID_INPUT' }))
  })
  it("slug de l'organisation : stable, ASCII, suffixé par l'onboarding", () => {
    expect(organizationSlug('Société Générale & Cie', 'onb_0123456789abcdef01234567')).toBe('societe-generale-cie-01234567')
    expect(organizationSlug('***', 'onb_0123456789abcdef01234567')).toBe('structure-01234567')
  })
})

describe('configuration', () => {
  const ctx = { baseUrl: 'https://console.example.test', production: true }
  const keys = { RMM_ESIGN_OPENAPI_URL: 'https://test.esignature.openapi.com/', RMM_ESIGN_OPENAPI_TOKEN: 't' }
  it('désactivé par défaut : drapeau absent ou faux, même avec des clés posées', () => {
    expect(loadOnboardingConfig({}, ctx)).toEqual({ unavailable: 'disabled' })
    expect(loadOnboardingConfig({ RMM_ESIGN_OPENAPI_ENABLED: 'false', ...keys }, ctx)).toEqual({ unavailable: 'disabled' })
    // Drapeau éteint : des variables Openapi incohérentes ne bloquent pas le démarrage.
    expect(loadOnboardingConfig({ RMM_ESIGN_OPENAPI_URL: 'http://x.test', RMM_ESIGN_OPENAPI_CALLBACK_SECRET: 'court', RMM_ESIGN_OPENAPI_CALLBACK_CIDRS: 'pas-une-ip' }, ctx)).toEqual({ unavailable: 'disabled' })
    expect(isUnavailable(loadOnboardingConfig({}, ctx))).toBe(true)
  })
  it('drapeau actif sans clés : indisponible, sans erreur de démarrage', () => {
    expect(loadOnboardingConfig({ RMM_ESIGN_OPENAPI_ENABLED: 'true' }, ctx)).toEqual({ unavailable: 'keys_missing' })
    expect(() => loadOnboardingConfig({ RMM_ESIGN_OPENAPI_ENABLED: 'oui' }, ctx)).toThrow(ConfigError)
  })
  it('Openapi actif : URL et jeton ensemble, HTTPS ; adresses dérivées de l’URL de base', () => {
    const on = { RMM_ESIGN_OPENAPI_ENABLED: 'true' }
    const c = loadOnboardingConfig({ ...on, ...keys, RMM_ESIGN_OPENAPI_CALLBACK_SECRET: 'c'.repeat(32) }, ctx)
    expect(c).toEqual({
      esign: { provider: 'openapi', baseUrl: 'https://test.esignature.openapi.com', token: 't', callbackSecret: 'c'.repeat(32), callbackCidrs: [] },
      companyRegistryUrl: 'https://recherche-entreprises.api.gouv.fr',
      foreign: { vies: null, companiesHouse: null, contractEnabled: false },
      callbackUrl: 'https://console.example.test/api/public/esign/openapi',
      completeUrl: 'https://console.example.test/onboarding',
    })
    expect(() => loadOnboardingConfig({ ...on, RMM_ESIGN_OPENAPI_URL: 'https://x.test' }, ctx)).toThrow(ConfigError)
    expect(() => loadOnboardingConfig({ ...on, RMM_ESIGN_OPENAPI_TOKEN: 't' }, ctx)).toThrow(ConfigError)
    expect(() => loadOnboardingConfig({ ...on, RMM_ESIGN_OPENAPI_URL: 'http://x.test', RMM_ESIGN_OPENAPI_TOKEN: 't' }, ctx)).toThrow(ConfigError)
    expect(() => loadOnboardingConfig({ ...on, ...keys, RMM_ESIGN_OPENAPI_CALLBACK_SECRET: 'court' }, ctx)).toThrow(ConfigError)
  })
  it('liste d’IP du callback : vide par défaut, adresses et CIDR lus, valeur illisible refusée', () => {
    const on = { RMM_ESIGN_OPENAPI_ENABLED: 'true', ...keys }
    const cidrs = (value?: string) => {
      const c = loadOnboardingConfig({ ...on, ...(value === undefined ? {} : { RMM_ESIGN_OPENAPI_CALLBACK_CIDRS: value }) }, ctx)
      return isUnavailable(c) || c.esign.provider !== 'openapi' ? null : c.esign.callbackCidrs
    }
    expect(cidrs()).toEqual([])
    expect(cidrs('203.0.113.7, 198.51.100.0/24 2001:db8::/32')).toHaveLength(3)
    expect(() => cidrs('pas-une-ip')).toThrow(/RMM_ESIGN_OPENAPI_CALLBACK_CIDRS/)
  })
  it('pas de callback pour une console en http://localhost (interrogation seule)', () => {
    const c = loadOnboardingConfig({ RMM_ESIGN_OPENAPI_ENABLED: 'true', RMM_ESIGN_OPENAPI_URL: 'https://x.test', RMM_ESIGN_OPENAPI_TOKEN: 't', RMM_ESIGN_OPENAPI_CALLBACK_SECRET: 'c'.repeat(32) }, { baseUrl: 'http://localhost:3000', production: false })
    expect(isUnavailable(c) ? null : [c.callbackUrl, c.completeUrl]).toEqual([null, 'http://localhost:3000/onboarding'])
  })
  it('signature factice : hors production seulement, exclusive d’Openapi', () => {
    const fake = loadOnboardingConfig({ RMM_ESIGN_FAKE: 'true' }, { ...ctx, production: false })
    expect(isUnavailable(fake) ? null : fake.esign).toEqual({ provider: 'fake' })
    expect(() => loadOnboardingConfig({ RMM_ESIGN_FAKE: 'true' }, ctx)).toThrow(/production/)
    expect(() => loadOnboardingConfig({ RMM_ESIGN_FAKE: 'true', RMM_ESIGN_OPENAPI_ENABLED: 'true', ...keys }, { ...ctx, production: false })).toThrow(ConfigError)
    expect(() => loadOnboardingConfig({ RMM_ESIGN_FAKE: 'oui' }, ctx)).toThrow(ConfigError)
  })
  it('lue par loadConfig', () => {
    const base = { DATABASE_URL: 'postgres://x', BETTER_AUTH_URL: 'https://console.example.test', BETTER_AUTH_SECRET: 'x'.repeat(32) }
    expect(loadConfig(base).onboarding).toEqual({ unavailable: 'disabled' })
    const fake = loadConfig({ ...base, RMM_ESIGN_FAKE: 'true' }).onboarding
    expect(fake && !isUnavailable(fake) ? fake.esign.provider : null).toBe('fake')
  })
})
