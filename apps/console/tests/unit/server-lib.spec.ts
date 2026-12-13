// Configuration, courriels et description des entrées d'audit (S8).
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { describe, expect, it, vi } from 'vitest'

import { createMemoryAuditSink, describeAuthAction } from '../../server/lib/audit'
import { ConfigError, loadConfig } from '../../server/lib/config'
import { BRAND_MARK_PATH, EMAIL_LOGO_PATH, brandMarkUrl } from '../../server/lib/email/brand-mark'
import { DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES } from '../../server/lib/download-page-exemptions'
import { isExemptPath } from '../../server/lib/ip-filter-handler'
import { invitationMail, localeFromHeaders, resetPasswordMail, verifyEmailMail } from '../../server/lib/mail-templates'
import { createMailer } from '../../server/lib/mailer'

const base = { DATABASE_URL: 'postgres://x', BETTER_AUTH_URL: 'https://console.example.test/', BETTER_AUTH_SECRET: 'x'.repeat(32) }

describe('loadConfig', () => {
  it('valeurs par défaut', () => {
    const c = loadConfig(base)
    expect(c.baseUrl).toBe('https://console.example.test')
    expect(c.jwtIssuer).toBe('https://console.example.test')
    expect(c.jwtAudience).toBe('rmm-server')
    expect(c.smtp).toBeNull()
  })
  it('SMTP seulement si hôte ET port', () => {
    expect(loadConfig({ ...base, SMTP_HOST: '127.0.0.1' }).smtp).toBeNull()
    expect(loadConfig({ ...base, SMTP_HOST: '127.0.0.1', SMTP_PORT: '1025' }).smtp).toMatchObject({ host: '127.0.0.1', port: 1025, secure: false })
  })
  it('refuse un secret court ou une variable manquante', () => {
    expect(() => loadConfig({ ...base, BETTER_AUTH_SECRET: 'court' })).toThrow(ConfigError)
    expect(() => loadConfig({ BETTER_AUTH_URL: base.BETTER_AUTH_URL })).toThrow(ConfigError)
  })
  it('refuse une URL publique en http:// hors boucle locale (cookies sans Secure, issue #23)', () => {
    for (const url of ['http://console.example.test', 'http://10.0.0.5:3000', 'http://localhost.example.test', 'ftp://console.example.test']) {
      expect(() => loadConfig({ ...base, BETTER_AUTH_URL: url }), url).toThrow(/https:\/\//)
    }
    for (const url of ['http://localhost:3000', 'http://127.0.0.1:3000', 'http://[::1]:3000', 'http://console.rmm.localhost']) {
      expect(loadConfig({ ...base, BETTER_AUTH_URL: url }).baseUrl, url).toBe(url)
    }
  })
})

describe('mailer', () => {
  const message = resetPasswordMail('fr', 'a@b.test', 'Alice', 'https://console.example.test/reset?token=secret')

  it('SMTP défini : passe par le transport', async () => {
    const sendMail = vi.fn(async () => ({}))
    const mailer = createMailer({ from: 'RMM <no-reply@x>', smtp: { host: 'h', port: 1025, secure: false }, production: true, createTransport: () => ({ sendMail }) })
    await mailer.send(message)
    expect(sendMail).toHaveBeenCalledWith(expect.objectContaining({ to: 'a@b.test', from: 'RMM <no-reply@x>' }))
  })

  it('développement sans SMTP : journal explicite avec le lien', async () => {
    const info = vi.fn()
    await createMailer({ from: 'f', smtp: null, production: false, logger: { info, error: vi.fn() } }).send(message)
    expect(info.mock.calls[0]?.[0]).toMatch(/^\[mail:dev\].*token=secret/s)
  })

  it('production sans SMTP : erreur journalisée, jamais le lien', async () => {
    const error = vi.fn()
    const info = vi.fn()
    await createMailer({ from: 'f', smtp: null, production: true, logger: { info, error } }).send(message)
    expect(info).not.toHaveBeenCalled()
    expect(String(error.mock.calls[0]?.[0])).not.toContain('token=secret')
  })
})

describe('gabarits de courriel', () => {
  it('langue : cookie, puis Accept-Language, puis français', () => {
    expect(localeFromHeaders(new Headers({ cookie: 'a=1; rmm_locale=en' }))).toBe('en')
    expect(localeFromHeaders(new Headers({ 'accept-language': 'en-GB,en;q=0.9' }))).toBe('en')
    expect(localeFromHeaders(null)).toBe('fr')
  })
  it("l'invitation nomme l'organisation et le rôle traduit, HTML échappé", () => {
    const m = invitationMail('fr', 'b@c.test', 'Julien <script>', 'Cabinet Morel', 'technician', 'https://x/invitation/abc')
    expect(m.subject).toContain('Cabinet Morel')
    expect(m.text).toContain('Technicien')
    expect(m.html).not.toContain('<script>')
    expect(m.html).toContain('Julien &lt;script&gt;')
  })
  it('HTML compilé par Maizzle : document complet, lien et textes injectés, aucun jeton résiduel', () => {
    const url = 'https://console.example.test/reset?token=a&b=c'
    for (const m of [
      resetPasswordMail('fr', 'a@b.test', 'Alice', url),
      verifyEmailMail('en', 'a@b.test', 'Alice', url),
      invitationMail('en', 'a@b.test', 'Julien', 'Cabinet Morel', 'admin', url),
    ]) {
      expect(m.html).toMatch(/^<!DOCTYPE html>/i)
      expect(m.html).not.toMatch(/\[\[\w+\]\]/)
      expect(m.html).toContain('href="https://console.example.test/reset?token=a&amp;b=c"')
      expect(m.html).toContain('console.example.test</a>')
    }
    expect(resetPasswordMail('fr', 'a@b.test', 'Alice', url).html).toContain('Bonjour Alice,')
    const invitation = invitationMail('en', 'a@b.test', 'Julien', 'Cabinet Morel', 'admin', url)
    expect(invitation.html).toContain('Join Cabinet Morel')
    expect(invitation.html).toContain('Administrator')
  })
  it('palette PALMI, logo et pied traduits pour tous les courriels', () => {
    for (const locale of ['fr', 'en'] as const) {
      const url = 'https://console.example.test/reset?token=a'
      for (const m of [resetPasswordMail(locale, 'a@b.test', 'Alice', url), verifyEmailMail(locale, 'a@b.test', 'Alice', url), invitationMail(locale, 'a@b.test', 'Julien', 'Cabinet Morel', 'technician', url)]) {
        for (const color of ['#f8f7fd', '#ffffff', '#e2e0f0', '#2b0e34', '#574e68', '#3b4fe0', '#685f78']) expect(m.html.toLowerCase()).toContain(color)
        expect(m.html).toContain('<img src="https://console.example.test/brand/palmi-logo-email.png" width="72" alt="PALMI"')
        expect(m.html).toMatch(/height="4" bgcolor="#3b4fe0"/)
        expect(m.html).toMatch(/font-size:12px;[^" ]*font-weight:700;[^" ]*text-transform:uppercase;color:#3b4fe0/)
        expect(m.html).not.toMatch(/rmm-hub|cid:|11\.5px|👋|🔑|✉️|#156cdd/i)
        expect(m).not.toHaveProperty('attachments')
        expect(m.html).toContain(locale === 'fr' ? 'Message automatique envoyé par la console PALMI.' : 'Automatic message sent by the PALMI console.')
      }
      const invite = invitationMail(locale, 'a@b.test', 'Julien', 'Cabinet Morel', 'technician', url).html!
      expect(invite).toMatch(/background:#e4e6fc;[^" ]*color:#3b4fe0/)
    }
  })
  it('logo dérivé de l’origine et accessible par les exemptions existantes', () => {
    for (const [base, origin] of [['https://rmm.client-a.test', 'https://rmm.client-a.test'], ['https://console.client-b.test:8443/sous/chemin', 'https://console.client-b.test:8443']] as const) {
      const logo = `${origin}/brand/palmi-logo-email.png`
      expect(brandMarkUrl(base)).toBe(logo)
      // Liens construits sur BETTER_AUTH_URL (auth.ts) : le logo suit l'installation, aucune adresse en dur.
      for (const locale of ['fr', 'en'] as const) {
        for (const m of [
          resetPasswordMail(locale, 'a@b.test', 'Alice', `${base}/reset-password/jeton?callbackURL=%2F`),
          verifyEmailMail(locale, 'a@b.test', 'Alice', `${base}/api/auth/verify-email?token=t`),
          invitationMail(locale, 'a@b.test', 'Julien', 'Cabinet Morel', 'admin', `${base}/invitation/abc?k=x`),
        ]) {
          expect(m.html).toContain(`<img src="${logo}" width="72" alt="PALMI"`)
          expect(m.html).not.toMatch(/pulsemyit|aidalinfo/i)
        }
      }
    }
    expect(isExemptPath(EMAIL_LOGO_PATH, new Set(), DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES)).toBe(true)
    expect(BRAND_MARK_PATH).toBe('/email/rmm-hub.png')
    expect(readFileSync(fileURLToPath(new URL(`../../public${BRAND_MARK_PATH}`, import.meta.url))).subarray(0, 8).toString('hex')).toBe('89504e470d0a1a0a')
  })
  it('contrastes AA de la palette des courriels', () => {
    const luminance = (hex: string) => {
      const channels = hex.match(/\w\w/g)!.map((part) => parseInt(part, 16) / 255).map((v) => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
      return 0.2126 * channels[0]! + 0.7152 * channels[1]! + 0.0722 * channels[2]!
    }
    for (const [fg, bg] of [['2b0e34','ffffff'], ['574e68','ffffff'], ['574e68','f0eff8'], ['3b4fe0','ffffff'], ['ffffff','3b4fe0'], ['3b4fe0','e4e6fc'], ['685f78','f8f7fd'], ['574e68','f8f7fd']]) {
      const values = [luminance(fg!), luminance(bg!)].sort((a,b) => a-b)
      expect((values[1]! + 0.05) / (values[0]! + 0.05), `${fg} sur ${bg}`).toBeGreaterThanOrEqual(4.5)
    }
  })
  it("police système : aucune requête vers un tiers à l'ouverture, Inter seulement si installée, Arial sous Outlook (#138)", () => {
    const base = 'https://rmm.client-a.test'
    const STACK = "Inter,-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif"
    for (const locale of ['fr', 'en'] as const) {
      for (const m of [
        resetPasswordMail(locale, 'a@b.test', 'Alice', `${base}/reset-password/jeton`),
        verifyEmailMail(locale, 'a@b.test', 'Alice', `${base}/api/auth/verify-email?token=t`),
        invitationMail(locale, 'a@b.test', 'Julien', 'Cabinet Morel', 'admin', `${base}/invitation/abc`),
      ]) {
        expect(m.html).toContain(`<html lang="${locale}"`)
        // Plus de Google Fonts, ni d'aucune ressource chargée à l'ouverture hors de la console.
        expect(m.html).not.toMatch(/fonts\.googleapis\.com|fonts\.gstatic\.com|<link\b|@import|url\(/i)
        const urls = [...m.html.matchAll(/https?:\/\/[^\s"'<>)]+/g)].map((u) => new URL(u[0]).origin)
        expect(urls.length).toBeGreaterThan(0)
        expect(new Set(urls)).toEqual(new Set([base]))
        // Pile de polices de la marque sur chaque texte (hors lien en chasse fixe et bloc Outlook).
        expect(m.html).toContain(`font-family:${STACK};`)
        const families = [...m.html.matchAll(/font-family: ?([^;"]+)/g)].map((f) => f[1])
        for (const family of families) {
          expect([STACK, 'Arial, sans-serif !important', "'SFMono-Regular',Menlo,Consolas,monospace"]).toContain(family)
        }
        expect(m.html).toMatch(/<!--\[if mso\]>\s*<style>[^<]*font-family: Arial, sans-serif !important/)
      }
    }
  })
  it('logo PNG opaque exporté à 144 px de large', () => {
    const png = readFileSync(fileURLToPath(new URL(`../../public${EMAIL_LOGO_PATH}`, import.meta.url)))
    expect(png.subarray(0, 8).toString('hex')).toBe('89504e470d0a1a0a')
    expect(png.readUInt32BE(16)).toBe(144)
    expect(png[25]).toBe(2)
  })

})

describe("description des actions d'audit (S8)", () => {
  it('changement de rôle', () => {
    expect(describeAuthAction('/organization/update-member-role', { memberId: 'm1', role: 'viewer', organizationId: 'o1' }, undefined)).toMatchObject({
      action: 'member.role.update',
      targetType: 'member',
      targetId: 'm1',
      organizationId: 'o1',
      details: { role: 'viewer' },
    })
  })
  it('invitation, retrait, création', () => {
    expect(describeAuthAction('/organization/invite-member', { email: 'x@y.test', role: 'technician' }, { id: 'i1', organizationId: 'o1' })?.action).toBe('member.invite')
    expect(describeAuthAction('/organization/remove-member', { memberIdOrEmail: 'm2' }, undefined)?.action).toBe('member.remove')
    expect(describeAuthAction('/organization/create', { name: 'A', slug: 'a' }, { id: 'o9' })).toMatchObject({ action: 'organization.create', organizationId: 'o9' })
  })
  it('chemins non sensibles ignorés', () => {
    expect(describeAuthAction('/get-session', undefined, {})).toBeNull()
    expect(describeAuthAction('/organization/list', undefined, [])).toBeNull()
  })
  it('puits mémoire', async () => {
    const sink = createMemoryAuditSink()
    await sink.record({ occurredAt: 't', action: 'a', result: 'success', actor: { userId: 'u', email: null }, organizationId: null, target: { type: 'x', id: null }, ip: null, details: {} })
    expect(sink.entries).toHaveLength(1)
  })
})
