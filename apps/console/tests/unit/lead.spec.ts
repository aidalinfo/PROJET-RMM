// Formulaires du site reliés à Brevo (issue #205) : configuration, validation, limite de débit, CORS,
// champ piège, appel à Brevo simulé. Aucun appel réseau.
import { describe, expect, it, vi } from 'vitest'

import { brevoContactBody, clientRateKey, createRateLimiter, handleLead, LeadConfigError, loadLeadConfig, validateLead, type FetchLike, type LeadConfig, type LeadDeps, type LeadRequest } from '../../server/lib/lead'

const ORIGIN = 'https://site.example.test'
const KEY = 'k'.repeat(32)
const config: LeadConfig = { apiKey: 'cle-factice', altchaKey: KEY, lists: { trial: 39, contact: 40, founder: 41, newsletter: 42, waitlist: 43 }, allowedOrigins: [ORIGIN] }
const good = { form: 'newsletter', email: 'Ada@Example.org', consent: true, altcha: 'solution-factice' }

/** Requête de test ; `body: null` = corps absent ou trop grand (ce que rend la lecture bornée). */
function request(body: unknown, over: Partial<LeadRequest> & { body?: string | null } = {}): LeadRequest {
  const { body: forced, ...rest } = over
  const raw = forced !== undefined ? forced : typeof body === 'string' ? body : JSON.stringify(body)
  return { method: 'POST', origin: ORIGIN, contentType: 'application/json', ip: '203.0.113.7', readBody: async () => raw, ...rest }
}

function deps(over: Partial<LeadDeps> = {}, status = 201): LeadDeps & { fetch: ReturnType<typeof vi.fn> } {
  const fetch = vi.fn<FetchLike>(async () => ({ status }))
  return { config, limiter: createRateLimiter(100, 60_000), globalLimiter: createRateLimiter(1000, 60_000), verifyAltcha: () => true, fetch, ...over } as LeadDeps & { fetch: ReturnType<typeof vi.fn> }
}

describe('configuration', () => {
  it('sans BREVO_API_KEY : fonction désactivée', () => {
    expect(loadLeadConfig({})).toBeNull()
    expect(loadLeadConfig({ BREVO_API_KEY: '  ' })).toBeNull()
  })
  it('lit les listes et les origines depuis l’environnement', () => {
    const c = loadLeadConfig({ BREVO_API_KEY: 'k', ALTCHA_HMAC_KEY: KEY, RMM_LEAD_LIST_TRIAL: '39', RMM_LEAD_LIST_NEWSLETTER: '42', RMM_LEAD_ALLOWED_ORIGINS: `${ORIGIN}, http://localhost:3000, ${ORIGIN}` })
    expect(c).toEqual({ apiKey: 'k', altchaKey: KEY, lists: { trial: 39, newsletter: 42 }, allowedOrigins: [ORIGIN, 'http://localhost:3000'] })
  })
  it('la clé HMAC ALTCHA est obligatoire avec la clé Brevo, 32 caractères au moins', () => {
    expect(() => loadLeadConfig({ BREVO_API_KEY: 'k' })).toThrow(LeadConfigError)
    expect(() => loadLeadConfig({ BREVO_API_KEY: 'k', ALTCHA_HMAC_KEY: 'courte' })).toThrow(LeadConfigError)
  })
  it('refuse une liste ou une origine mal écrite', () => {
    expect(() => loadLeadConfig({ BREVO_API_KEY: 'k', ALTCHA_HMAC_KEY: KEY, RMM_LEAD_LIST_TRIAL: 'abc' })).toThrow(LeadConfigError)
    expect(() => loadLeadConfig({ BREVO_API_KEY: 'k', ALTCHA_HMAC_KEY: KEY, RMM_LEAD_ALLOWED_ORIGINS: 'http://exemple.org' })).toThrow(LeadConfigError)
    expect(() => loadLeadConfig({ BREVO_API_KEY: 'k', ALTCHA_HMAC_KEY: KEY, RMM_LEAD_ALLOWED_ORIGINS: 'https://exemple.org/' })).toThrow(LeadConfigError)
  })
})

describe('validation', () => {
  it('normalise l’adresse et accepte les champs facultatifs', () => {
    expect(validateLead({ ...good, firstName: ' Ada ', devices: 12, phone: '+33 6 12 34 56 78' })).toMatchObject({ email: 'ada@example.org', firstName: 'Ada', devices: 12 })
  })
  it.each([
    [{ ...good, form: 'autre' }, 'invalid_request', 'form'],
    [{ ...good, consent: false }, 'consent_required', 'consent'],
    [{ ...good, consent: 'true' }, 'consent_required', 'consent'],
    [{ ...good, email: 'pas-une-adresse' }, 'invalid_request', 'email'],
    [{ ...good, email: 'a@b.c' }, 'invalid_request', 'email'],
    [{ ...good, email: 'a b@example.org' }, 'invalid_request', 'email'],
    [{ ...good, company: 'x'.repeat(151) }, 'invalid_request', 'company'],
    [{ ...good, firstName: 42 }, 'invalid_request', 'firstName'],
    [{ ...good, phone: 'abc' }, 'invalid_request', 'phone'],
    [{ ...good, devices: 0 }, 'invalid_request', 'devices'],
    [{ ...good, devices: '12' }, 'invalid_request', 'devices'],
    [{ ...good, message: 'a\u0000b' }, 'invalid_request', 'message'],
    [{ form: 'contact', email: 'a@example.org', consent: true }, 'invalid_request', 'message'],
  ])('refuse %j', (body, code, field) => {
    expect(() => validateLead(body)).toThrow(expect.objectContaining({ code, field }))
  })
})

describe('corps envoyé à Brevo', () => {
  it('crée ou met à jour le contact dans la liste du formulaire', () => {
    const input = validateLead({ form: 'trial', email: 'a@example.org', consent: true, company: 'Acme', devices: 30, utm: 'utm_source=x' })
    expect(brevoContactBody(input, 39)).toEqual({
      email: 'a@example.org',
      attributes: { OPT_IN: true, SOURCE: 'site', ENTREPRISE: 'Acme', NB_APPAREILS: 30, UTM: 'utm_source=x', OFFRE: 'trial' },
      listIds: [39],
      updateEnabled: true,
    })
  })
})

describe('liste d’attente du SaaS', () => {
  it('société et nombre d’appareils vont dans la liste 43, OFFRE = waitlist', async () => {
    const d = deps()
    const res = await handleLead(request({ form: 'waitlist', email: 'a@example.org', company: 'Acme', devices: 25, consent: true, altcha: 'x' }), d)
    expect(res.status).toBe(200)
    const init = d.fetch.mock.calls[0]![1] as { body: string }
    expect(JSON.parse(init.body)).toEqual({ email: 'a@example.org', attributes: { OPT_IN: true, SOURCE: 'site', ENTREPRISE: 'Acme', NB_APPAREILS: 25, OFFRE: 'waitlist' }, listIds: [43], updateEnabled: true })
  })
  it('sans consentement ou sans preuve de travail : refusée', async () => {
    const body = { form: 'waitlist', email: 'a@example.org', altcha: 'x' }
    expect((await handleLead(request({ ...body, consent: false }), deps())).status).toBe(400)
    expect((await handleLead(request({ ...body, consent: true }), deps({ verifyAltcha: () => false }))).status).toBe(400)
  })
  it('liste lue dans RMM_LEAD_LIST_WAITLIST', () => {
    expect(loadLeadConfig({ BREVO_API_KEY: 'k', ALTCHA_HMAC_KEY: KEY, RMM_LEAD_LIST_WAITLIST: '43' })?.lists).toEqual({ waitlist: 43 })
  })
})

describe('traitement d’une requête', () => {
  it('succès : un appel à Brevo avec la clé en en-tête, jamais dans le corps', async () => {
    const d = deps()
    const res = await handleLead(request(good), d)
    expect(res).toMatchObject({ status: 200, body: { ok: true } })
    expect(res.headers['Access-Control-Allow-Origin']).toBe(ORIGIN)
    expect(d.fetch).toHaveBeenCalledTimes(1)
    const [url, init] = d.fetch.mock.calls[0] as [string, { headers: Record<string, string>; body: string }]
    expect(url).toBe('https://api.brevo.com/v3/contacts')
    expect(init.headers['api-key']).toBe('cle-factice')
    expect(init.body).not.toContain('cle-factice')
    expect(JSON.parse(init.body)).toMatchObject({ listIds: [42], updateEnabled: true })
  })
  it('contact existant mis à jour (204) : succès', async () => {
    expect((await handleLead(request(good), deps({}, 204))).status).toBe(200)
  })
  it('sans configuration : 503 sans appel', async () => {
    const d = deps({ config: null })
    expect((await handleLead(request(good), d)).status).toBe(503)
    expect(d.fetch).not.toHaveBeenCalled()
  })
  it('formulaire sans liste configurée : 503', async () => {
    const d = deps({ config: { ...config, lists: {} } })
    expect((await handleLead(request(good), d)).status).toBe(503)
    expect(d.fetch).not.toHaveBeenCalled()
  })
  it('origine inconnue : 403, sans en-tête CORS', async () => {
    const d = deps()
    const res = await handleLead(request(good, { origin: 'https://pirate.example' }), d)
    expect(res.status).toBe(403)
    expect(res.headers['Access-Control-Allow-Origin']).toBeUndefined()
    expect(d.fetch).not.toHaveBeenCalled()
  })
  it('pré-requête : 204 avec les en-têtes CORS', async () => {
    const res = await handleLead(request(null, { method: 'OPTIONS', body: null }), deps())
    expect(res.status).toBe(204)
    expect(res.headers['Access-Control-Allow-Methods']).toContain('POST')
  })
  it('méthode et type de contenu', async () => {
    expect((await handleLead(request(good, { method: 'GET' }), deps())).status).toBe(405)
    expect((await handleLead(request(good, { contentType: 'text/plain' }), deps())).status).toBe(415)
    expect((await handleLead(request(good, { contentType: 'application/x-www-form-urlencoded' }), deps())).status).toBe(415)
  })
  it('corps invalide, trop gros, ou consentement absent : 400 / 413', async () => {
    expect((await handleLead(request('{pas du json'), deps())).status).toBe(400)
    expect((await handleLead(request('[]'), deps())).status).toBe(400)
    expect((await handleLead(request({ ...good, message: 'x'.repeat(9000) }), deps())).status).toBe(413)
    const res = await handleLead(request({ ...good, consent: false }), deps())
    expect(res).toMatchObject({ status: 400, body: { error: 'consent_required' } })
  })
  it('preuve de travail absente, fausse ou rejouée : 400 sans appel à Brevo', async () => {
    const d = deps({ verifyAltcha: () => false })
    const res = await handleLead(request(good), d)
    expect(res).toMatchObject({ status: 400, body: { error: 'captcha_failed' } })
    expect(d.fetch).not.toHaveBeenCalled()
    const seen: unknown[] = []
    await handleLead(request({ ...good, altcha: undefined }), deps({ verifyAltcha: (p) => (seen.push(p), true) }))
    expect(seen).toEqual([undefined])
  })
  it('une faute de saisie ne consomme pas le défi', async () => {
    const verify = vi.fn(() => true)
    await handleLead(request({ ...good, email: 'faux' }), deps({ verifyAltcha: verify }))
    expect(verify).not.toHaveBeenCalled()
  })
  it('champ piège rempli : succès apparent, rien n’est envoyé', async () => {
    const d = deps()
    const res = await handleLead(request({ ...good, website: 'http://spam.example' }), d)
    expect(res).toMatchObject({ status: 200, body: { ok: true } })
    expect(d.fetch).not.toHaveBeenCalled()
  })
  it('limite de débit par adresse : 429 avec Retry-After, une autre adresse passe', async () => {
    const d = deps({ limiter: createRateLimiter(2, 60_000) })
    expect((await handleLead(request(good), d)).status).toBe(200)
    expect((await handleLead(request(good), d)).status).toBe(200)
    const limited = await handleLead(request(good), d)
    expect(limited.status).toBe(429)
    expect(Number(limited.headers['Retry-After'])).toBeGreaterThan(0)
    expect((await handleLead(request(good, { ip: '198.51.100.9' }), d)).status).toBe(200)
  })
  it('Brevo en erreur ou injoignable : 502, sans donnée du visiteur dans le journal', async () => {
    const log = vi.fn()
    expect((await handleLead(request(good), deps({ log }, 400))).status).toBe(502)
    const down = deps({ log })
    down.fetch.mockRejectedValueOnce(new Error('connexion à ada@example.org refusée'))
    expect((await handleLead(request(good), down)).status).toBe(502)
    expect(JSON.stringify(log.mock.calls)).not.toContain('ada@')
    expect(JSON.stringify(log.mock.calls)).not.toContain('cle-factice')
  })
})

describe('#296 : le corps n’est lu qu’après les contrôles qui n’en ont pas besoin', () => {
  it('fonction désactivée, origine refusée, méthode, type de contenu, débit : aucune lecture du corps', async () => {
    const readBody = vi.fn(async () => JSON.stringify(good))
    const ask = (over: Partial<LeadRequest>, d: LeadDeps = deps()) => handleLead({ ...request(good), readBody, ...over }, d)
    expect((await ask({}, deps({ config: null }))).status).toBe(503)
    expect((await ask({ origin: 'https://pirate.example' })).status).toBe(403)
    expect((await ask({ method: 'GET' })).status).toBe(405)
    expect((await ask({ contentType: 'text/plain' })).status).toBe(415)
    const full = createRateLimiter(1, 60_000)
    full.hit('203.0.113.7')
    const limited = deps({ limiter: full })
    expect((await ask({}, limited)).status).toBe(429)
    expect(readBody).not.toHaveBeenCalled()
    expect((await ask({})).status).toBe(200)
    expect(readBody).toHaveBeenCalledTimes(1)
  })
  it('corps absent ou au-delà de la borne (lecture arrêtée) : 413 sans appel à Brevo', async () => {
    const d = deps()
    expect((await handleLead(request(good, { body: null }), d)).status).toBe(413)
    expect(d.fetch).not.toHaveBeenCalled()
  })
})

describe('#306 : débit par préfixe /64 en IPv6 et plafond de l’instance', () => {
  it('six envois depuis six adresses du même /64 : le sixième est refusé (429)', async () => {
    const d = deps({ limiter: createRateLimiter(5, 60_000) })
    for (let i = 1; i <= 5; i++) expect((await handleLead(request(good, { ip: `2001:db8:abcd:12::${i.toString(16)}` }), d)).status).toBe(200)
    expect((await handleLead(request(good, { ip: '2001:db8:abcd:12:ffff:ffff:ffff:ffff' }), d)).status).toBe(429)
    expect((await handleLead(request(good, { ip: '2001:db8:abcd:13::1' }), d)).status).toBe(200)
  })
  it('plafond de l’instance atteint depuis des adresses distinctes : 503 avec Retry-After, rien n’est envoyé à Brevo', async () => {
    const d = deps({ globalLimiter: createRateLimiter(2, 60_000) })
    expect((await handleLead(request(good, { ip: '198.51.100.1' }), d)).status).toBe(200)
    expect((await handleLead(request(good, { ip: '198.51.100.2' }), d)).status).toBe(200)
    const capped = await handleLead(request(good, { ip: '198.51.100.3' }), d)
    expect(capped).toMatchObject({ status: 503, body: { error: 'unavailable' } })
    expect(Number(capped.headers['Retry-After'])).toBeGreaterThan(0)
    expect(d.fetch).toHaveBeenCalledTimes(2)
  })
  it('un envoi refusé avant Brevo (validation, preuve de travail) ne consomme pas le plafond', async () => {
    const d = deps({ globalLimiter: createRateLimiter(1, 60_000), verifyAltcha: () => false })
    expect((await handleLead(request(good), d)).status).toBe(400)
    expect((await handleLead(request({ ...good, email: 'faux' }), d)).status).toBe(400)
    expect((await handleLead(request(good), { ...d, verifyAltcha: () => true })).status).toBe(200)
  })
  it('clé de débit : IPv4 telle quelle, IPv4 projetée, /64 en IPv6, inconnue', () => {
    expect(clientRateKey('203.0.113.7')).toBe('203.0.113.7')
    expect(clientRateKey('::ffff:203.0.113.7')).toBe('203.0.113.7')
    expect(clientRateKey('2001:db8:abcd:12:1:2:3:4')).toBe('2001:db8:abcd:12::/64')
    expect(clientRateKey('[2001:DB8:ABCD:12::9]')).toBe('2001:db8:abcd:12::/64')
    expect(clientRateKey('')).toBe('unknown')
    expect(clientRateKey(null)).toBe('unknown')
    expect(clientRateKey('pas une adresse')).toBe('unknown')
  })
})

describe('limiteur', () => {
  it('rouvre la fenêtre une fois écoulée et borne la mémoire', () => {
    const l = createRateLimiter(1, 1000, 2)
    expect(l.hit('a', 0)).toBeNull()
    expect(l.hit('a', 500)).toBe(1)
    expect(l.hit('a', 1001)).toBeNull()
    l.hit('b', 1002)
    l.hit('c', 1003)
    l.hit('d', 1004)
    expect(l.hit('d', 1005)).not.toBeNull()
  })
})
