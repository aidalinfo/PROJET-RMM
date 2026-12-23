// Inscription libre (ADR 0035, lot L3), sans base : fermée par défaut, refus d'une ouverture incomplète,
// validation du formulaire côté serveur, liens des documents, résolution du défi ALTCHA dans le navigateur.
import { createHash } from 'node:crypto'
import { readdirSync, readFileSync } from 'node:fs'

import { describe, expect, it, vi } from 'vitest'

import { solveAltcha } from '../../app/utils/altcha-solver'
import { ALTCHA_MAX_NUMBER, ALTCHA_SIGNUP_MAX_NUMBER, createAltchaChallenge, createUsedChallenges, verifyAltchaPayload } from '../../server/lib/altcha'
import { loadConfig } from '../../server/lib/config'
import { ConfigError } from '../../server/lib/config-error'
import { RESET_TTL_SECONDS } from '../../server/lib/auth'
import { signupExistingMail, signupMail } from '../../server/lib/mail-templates'
import { loadSignupConfig, loadSignupMode } from '../../server/lib/signup/config'
import { PUBLIC_MAIL_LIMITS } from '../../server/lib/signup/mail-limit'
import { parseSignupAccount, parseSignupEmail, parseSignupOrganization, reservedOrganizationId, SignupError } from '../../server/lib/signup/service'
import { LEGAL_DOCUMENT_PATHS, legalDocumentLinks } from '../../shared/legal-links'
import { isSelfServiceOrganization, SIGNUP_LINK_HOURS, signupLinkPath, signupLinkToken } from '../../shared/signup'

const OPEN = {
  RMM_SIGNUP_MODE: 'self-service',
  ALTCHA_HMAC_KEY: 'k'.repeat(32),
  NUXT_PUBLIC_LEGAL_BASE_URL: 'https://pages.example.test',
  RMM_LEGAL_VERSIONS: JSON.stringify({ cgu: '2026-12', cgv: '2026-11', privacy: 'v3', dpa: '1.0' }),
  RMM_SIGNUP_MAX_PER_IP_PER_DAY: '3',
  RMM_SIGNUP_MAX_PER_DAY: '50',
  RMM_SIGNUP_MAX_TRIAL_ORGS: '100',
}
const HOSTED = { hosted: true, production: true, smtp: true }

describe('ouverture', () => {
  it('fermée par défaut, en auto-hébergé comme en hébergé, même avec les autres réglages posés', () => {
    for (const context of [HOSTED, { ...HOSTED, hosted: false }]) {
      expect(loadSignupConfig({}, context)).toBeNull()
      expect(loadSignupConfig({ ...OPEN, RMM_SIGNUP_MODE: undefined }, context)).toBeNull()
      expect(loadSignupConfig({ ...OPEN, RMM_SIGNUP_MODE: ' ' }, context)).toBeNull()
      expect(loadSignupConfig({ ...OPEN, RMM_SIGNUP_MODE: 'invitation' }, context)).toBeNull()
    }
    expect(loadConfig({ BETTER_AUTH_URL: 'https://console.example.test', BETTER_AUTH_SECRET: 's'.repeat(32), DATABASE_URL: 'postgres://rmm@db/rmm' }).signup).toBeNull()
  })
  it('valeur inconnue : erreur, jamais une ouverture', () => {
    for (const RMM_SIGNUP_MODE of ['open', 'true', 'Self-Service']) expect(() => loadSignupMode({ RMM_SIGNUP_MODE })).toThrow(ConfigError)
  })
  it('ouverte : versions, liens et plafonds viennent de la configuration', () => {
    expect(loadSignupConfig({ ...OPEN, RMM_SIGNUP_BLOCKED_DOMAINS: ' Jetable.example , autre.test,' }, HOSTED)).toMatchObject({
      legalVersions: { cgu: '2026-12', cgv: '2026-11', privacy: 'v3', dpa: '1.0' },
      legalUrls: { dpa: 'https://pages.example.test/juridique/annexe-rgpd.html' },
      maxPerIpPerDay: 3,
      maxPerDay: 50,
      maxTrialOrgs: 100,
      blockedDomains: ['jetable.example', 'autre.test'],
    })
  })
  it('refusée hors mode hébergé, sans courriel, ou sans l’un de ses réglages : la variable est nommée', () => {
    expect(() => loadSignupConfig(OPEN, { ...HOSTED, hosted: false })).toThrow(/RMM_HOSTING_MODE/)
    expect(() => loadSignupConfig(OPEN, { ...HOSTED, smtp: false })).toThrow(/SMTP_HOST/)
    for (const name of Object.keys(OPEN).filter((n) => n !== 'RMM_SIGNUP_MODE')) {
      expect(() => loadSignupConfig({ ...OPEN, [name]: undefined }, HOSTED), name).toThrow(name)
    }
    for (const value of ['0', '-1', '1.5', 'dix']) expect(() => loadSignupConfig({ ...OPEN, RMM_SIGNUP_MAX_PER_DAY: value }, HOSTED), value).toThrow(/RMM_SIGNUP_MAX_PER_DAY/)
    for (const value of ['[]', '{', '{"cgu":"1"}', JSON.stringify({ ...JSON.parse(OPEN.RMM_LEGAL_VERSIONS), autre: '1' }), JSON.stringify({ ...JSON.parse(OPEN.RMM_LEGAL_VERSIONS), dpa: '' })]) {
      expect(() => loadSignupConfig({ ...OPEN, RMM_LEGAL_VERSIONS: value }, HOSTED), value).toThrow(/RMM_LEGAL_VERSIONS/)
    }
    expect(() => loadSignupConfig({ ...OPEN, RMM_SIGNUP_BLOCKED_DOMAINS: 'pas un domaine' }, HOSTED)).toThrow(/RMM_SIGNUP_BLOCKED_DOMAINS/)
  })
})

describe('documents à accepter', () => {
  it('liens dérivés de l’URL de base, rien sans elle', () => {
    expect(legalDocumentLinks('https://example.test/rmm')).toEqual({
      cgu: 'https://example.test/rmm/juridique/cgu.html',
      cgv: 'https://example.test/rmm/juridique/cgv.html',
      privacy: 'https://example.test/rmm/juridique/confidentialite.html',
      dpa: 'https://example.test/rmm/juridique/annexe-rgpd.html',
    })
    for (const base of [undefined, '', 'http://example.test', 'javascript:alert(1)', 'https://u:p@example.test']) expect(legalDocumentLinks(base), String(base)).toBeNull()
  })
  it('chaque document existe dans les pages publiées', () => {
    const pages = readdirSync(new URL('../../../landing/juridique/', import.meta.url)).map((f) => `juridique/${f}`)
    for (const path of Object.values(LEGAL_DOCUMENT_PATHS)) expect(pages).toContain(path)
  })
  it('aucune adresse de page juridique écrite en dur dans l’inscription', () => {
    for (const file of ['../../app/pages/inscription.vue', '../../app/components/SignupOrganizationForm.vue', '../../shared/signup.ts', '../../server/lib/signup/config.ts', '../../server/lib/signup/service.ts']) {
      expect(readFileSync(new URL(file, import.meta.url), 'utf8'), file).not.toMatch(/https?:\/\/[a-z]/)
    }
  })
})

describe('validation des formulaires', () => {
  const config = loadSignupConfig({ ...OPEN, RMM_SIGNUP_BLOCKED_DOMAINS: 'jetable.example' }, HOSTED)!
  const refusal = (run: () => unknown) => {
    try {
      run()
    } catch (error) {
      if (error instanceof SignupError) return [error.code, error.field]
      throw error
    }
    return null
  }

  it('adresse : en minuscules ; forme et domaine refusés, sous-domaines compris', () => {
    expect(parseSignupEmail({ email: ' Anne@Cabinet.example ' }, config)).toBe('anne@cabinet.example')
    for (const email of [undefined, 'anne', 'anne@local', 'a b@c.example', 'a\n@b.example']) expect(refusal(() => parseSignupEmail({ email }, config)), String(email)).toEqual(['SIGN_UP_INVALID', 'email'])
    for (const email of ['a@jetable.example', 'a@MX.Jetable.example']) expect(refusal(() => parseSignupEmail({ email }, config)), email).toEqual(['SIGN_UP_EMAIL_REFUSED', 'email'])
    expect(refusal(() => parseSignupEmail({ email: 'a@pasjetable.example' }, config))).toBeNull()
  })
  it('compte : nom et mot de passe', () => {
    const account = { name: ' Anne-Marie D’Été ', password: 'Un-Mot-De-Passe-42!' }
    expect(parseSignupAccount(account)).toEqual({ name: 'Anne-Marie D’Été', password: account.password })
    for (const name of [undefined, '', 'x'.repeat(101), 'Voir https://exemple.test', 'a\nb']) expect(refusal(() => parseSignupAccount({ ...account, name })), String(name)).toEqual(['SIGN_UP_INVALID', 'name'])
    for (const password of [undefined, 'court', 'x'.repeat(129)]) expect(refusal(() => parseSignupAccount({ ...account, password }))).toEqual(['SIGN_UP_INVALID', 'password'])
  })
  const organization = { organizationName: ' Cabinet Été & Fils ', country: 'FR', consents: { terms: true, privacy: true } }
  const parse = (over: Record<string, unknown> = {}) => parseSignupOrganization({ ...organization, ...over })
  it('organisation : nom et pays', () => {
    expect(parse()).toEqual({ organizationName: 'Cabinet Été & Fils', country: 'FR', newsletter: false })
    for (const organizationName of [undefined, ' ', 'x'.repeat(101), '<b>x</b>', 'https://exemple.test']) expect(refusal(() => parse({ organizationName })), String(organizationName)).toEqual(['SIGN_UP_INVALID', 'organizationName'])
    for (const country of [undefined, 'fr', 'XX']) expect(refusal(() => parse({ country })), String(country)).toEqual(['SIGN_UP_INVALID', 'country'])
  })
  it('chaque accord est exigé, et seul `true` en vaut un', () => {
    expect(refusal(() => parse({ consents: undefined }))).toEqual(['SIGN_UP_CONSENT_REQUIRED', 'terms'])
    expect(refusal(() => parse({ consents: { privacy: true } }))).toEqual(['SIGN_UP_CONSENT_REQUIRED', 'terms'])
    expect(refusal(() => parse({ consents: { terms: true } }))).toEqual(['SIGN_UP_CONSENT_REQUIRED', 'privacy'])
    expect(refusal(() => parse({ consents: { terms: 'true', privacy: true } }))).toEqual(['SIGN_UP_CONSENT_REQUIRED', 'terms'])
    expect(parse({ consents: { terms: true, privacy: true, newsletter: true } }).newsletter).toBe(true)
  })
  it('identifiant prévu : le même pour un même compte', () => {
    expect(reservedOrganizationId('compte')).toMatch(/^[0-9a-f]{32}$/)
    expect(reservedOrganizationId('compte')).toBe(reservedOrganizationId('compte'))
    expect(reservedOrganizationId('autre')).not.toBe(reservedOrganizationId('compte'))
  })
})

describe('courriels', () => {
  it('un envoi retenu laisse toujours un lien valable : fenêtres au plus égales à la validité des liens', () => {
    expect(PUBLIC_MAIL_LIMITS.windowMinutes * 60).toBeLessThanOrEqual(RESET_TTL_SECONDS)
    expect(SIGNUP_LINK_HOURS).toBeGreaterThanOrEqual(24)
    expect(PUBLIC_MAIL_LIMITS.otherPerWindow).toBeLessThan(PUBLIC_MAIL_LIMITS.perWindow)
  })
  it('lien : jeton dans le fragment, relu par la page', () => {
    const url = new URL(signupLinkPath('Abc_-9'), 'https://console.example.test')
    expect([url.pathname, url.search]).toEqual(['/inscription', ''])
    expect(signupLinkToken(url.hash)).toBe('Abc_-9')
    for (const hash of ['', '#', '#autre=1', '#jeton=']) expect(signupLinkToken(hash)).toBeNull()
  })
  it('lien d’inscription et compte existant : FR et EN, sans jeton de gabarit résiduel', () => {
    for (const locale of ['fr', 'en'] as const) {
      const link = signupMail(locale, 'a@b.example', 'https://console.example.test/inscription#jeton=abc')
      const existing = signupExistingMail(locale, 'a@b.example', 'https://console.example.test/login')
      expect(link.html).toContain('href="https://console.example.test/inscription#jeton=abc"')
      expect(existing.html).toContain('href="https://console.example.test/login"')
      expect(link.subject).not.toBe(existing.subject)
      for (const m of [link, existing]) {
        expect(m.html).not.toMatch(/\[\[\w+\]\]|undefined/)
        expect(m.text).toContain(locale === 'fr' ? 'Bonjour,' : 'Hello,')
      }
    }
  })
})

describe('origine d’une organisation', () => {
  it('objet ou JSON stocké ; toute autre valeur : non', () => {
    expect(isSelfServiceOrganization({ rmm: { origin: 'self_service' } })).toBe(true)
    expect(isSelfServiceOrganization('{"rmm":{"kind":"client","origin":"self_service"}}')).toBe(true)
    for (const value of [null, undefined, '', '{', {}, { rmm: { kind: 'client' } }, { origin: 'self_service' }]) expect(isSelfServiceOrganization(value)).toBe(false)
  })
})

describe('résolution du défi ALTCHA', () => {
  const KEY = 'k'.repeat(32)
  /** Défi du serveur dont le nombre est petit : le test ne cherche pas jusqu'à un million. */
  function small(number: number) {
    const real = createAltchaChallenge(KEY)
    const challenge = createHash('sha256').update(`${real.salt}${number}`).digest('hex')
    return { ...real, challenge }
  }
  it('retrouve le nombre et rend la main à la page', async () => {
    const payload = await solveAltcha(small(1234))
    expect(JSON.parse(Buffer.from(payload!, 'base64').toString())).toMatchObject({ algorithm: 'SHA-256', number: 1234 })
  })
  it('la solution d’un défi du serveur est acceptée une fois', async () => {
    const { createHmac } = await import('node:crypto')
    const c = small(42)
    const payload = await solveAltcha({ ...c, signature: createHmac('sha256', KEY).update(c.challenge).digest('hex') })
    const used = createUsedChallenges()
    expect(verifyAltchaPayload(payload, KEY, used)).toBe(true)
    expect(verifyAltchaPayload(payload, KEY, used)).toBe(false)
  })
  it('défi plus court pour l’inscription, qui ne vaut pas pour les formulaires du site, ni l’inverse', async () => {
    const { createHmac } = await import('node:crypto')
    expect(createAltchaChallenge(KEY, Date.now(), 'signup').maxnumber).toBe(ALTCHA_SIGNUP_MAX_NUMBER)
    expect(createAltchaChallenge(KEY).maxnumber).toBe(ALTCHA_MAX_NUMBER)
    for (const use of ['signup', 'form'] as const) {
      const { salt } = createAltchaChallenge(KEY, Date.now(), use)
      const challenge = createHash('sha256').update(`${salt}3`).digest('hex')
      const signature = createHmac('sha256', KEY).update(challenge).digest('hex')
      const payload = Buffer.from(JSON.stringify({ algorithm: 'SHA-256', challenge, number: 3, salt, signature })).toString('base64')
      const other = use === 'signup' ? 'form' : 'signup'
      expect(verifyAltchaPayload(payload, KEY, createUsedChallenges(), Date.now(), other), use).toBe(false)
      expect(verifyAltchaPayload(payload, KEY, createUsedChallenges(), Date.now(), use), use).toBe(true)
    }
  })
  it('sans solution, ou autre algorithme : null ; interruption : le calcul s’arrête', async () => {
    expect(await solveAltcha({ ...small(50), maxnumber: 10 })).toBeNull()
    expect(await solveAltcha({ ...small(1), algorithm: 'SHA-1' })).toBeNull()
    const clock = vi.spyOn(performance, 'now')
    let now = 0
    clock.mockImplementation(() => (now += 1000))
    const abort = new AbortController()
    const run = solveAltcha({ ...small(5000), maxnumber: 5000 }, abort.signal)
    abort.abort()
    await expect(run).rejects.toThrow()
    clock.mockRestore()
  })
})

describe('textes des écrans de démarrage', () => {
  const locales = ['fr', 'en'].map((l) => JSON.parse(readFileSync(new URL(`../../i18n/locales/${l}.json`, import.meta.url), 'utf8')) as { start: { crumb: string }; enrollment: { create: { description: string } } })
  it('titre d’en-tête assez court pour un téléphone', () => {
    for (const { start } of locales) expect(start.crumb.length).toBeLessThanOrEqual(12)
  })
  it('fenêtre d’ajout : aucun système n’est supposé avant de l’avoir choisi', () => {
    for (const { enrollment } of locales) expect(enrollment.create.description).not.toMatch(/Windows|Linux|macOS|Android/)
  })
})
