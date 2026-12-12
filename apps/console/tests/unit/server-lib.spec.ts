// Configuration, courriels et description des entrées d'audit (S8).
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { describe, expect, it, vi } from 'vitest'

import { createMemoryAuditSink, describeAuthAction } from '../../server/lib/audit'
import { ConfigError, loadConfig } from '../../server/lib/config'
import { BRAND_MARK_PATH, brandMarkUrl } from '../../server/lib/email/brand-mark'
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
  it('marque du brandbook : bleu #156cdd en aplat, signe « hub » servi par la console, pied lisible et traduit (#138)', () => {
    const url = 'https://console.example.test/reset?token=a'
    for (const m of [
      resetPasswordMail('fr', 'a@b.test', 'Alice', url),
      verifyEmailMail('en', 'a@b.test', 'Alice', url),
      invitationMail('fr', 'a@b.test', 'Julien', 'Cabinet Morel', 'admin', url),
    ]) {
      expect(m.html).toContain('#156cdd')
      // Ancien bleu, ancien gris de pied (3,2:1 sur blanc, 2,8:1 sur le fond) : plus aucun.
      expect(m.html).not.toMatch(/#2f5bd8|#8a8f9c/i)
      // Bandeau : aplat, plus de dégradé (#138).
      expect(m.html).not.toMatch(/gradient|#5d9bec/i)
      expect(m.html).toMatch(/height="4" bgcolor="#156cdd" style="[^"]*background: ?#156cdd;/)
      // Signe : PNG de la console, texte alternatif, carré bleu en fond si les images sont bloquées ;
      // plus de pièce jointe ni de `cid:`.
      expect(m.html).toContain('<img src="https://console.example.test/email/rmm-hub.png" width="20" height="20" alt="PALMI"')
      expect(m.html).toMatch(/bgcolor="#156cdd"[^>]*><img src="https:\/\/console\.example\.test\/email\/rmm-hub\.png"/)
      expect(m.html).not.toContain('cid:')
      expect(m.html).not.toContain('[[')
      expect(m).not.toHaveProperty('attachments')
    }
    const fr = resetPasswordMail('fr', 'a@b.test', 'Alice', url).html
    expect(fr).toContain('Message automatique envoyé par la console PALMI.')
    expect(fr).toMatch(/color:#5c6170;[^"]*">\s*Message automatique/)
    expect(verifyEmailMail('en', 'a@b.test', 'Alice', url).html).toContain('Automatic message sent by the PALMI console.')
  })
  it("adresse du signe : l'URL de base de l'installation, jamais une adresse en dur (#138)", () => {
    // Liens construits sur BETTER_AUTH_URL (auth.ts) : deux installations, dont une avec port et chemin.
    for (const [base, mark] of [
      ['https://rmm.client-a.test', 'https://rmm.client-a.test/email/rmm-hub.png'],
      ['https://console.client-b.test:8443/sous/chemin', 'https://console.client-b.test:8443/email/rmm-hub.png'],
    ] as const) {
      expect(brandMarkUrl(base)).toBe(mark)
      for (const locale of ['fr', 'en'] as const) {
        for (const m of [
          resetPasswordMail(locale, 'a@b.test', 'Alice', `${base}/reset-password/jeton?callbackURL=%2F`),
          verifyEmailMail(locale, 'a@b.test', 'Alice', `${base}/api/auth/verify-email?token=t`),
          invitationMail(locale, 'a@b.test', 'Julien', 'Cabinet Morel', 'admin', `${base}/invitation/abc?k=x`),
        ]) {
          expect(m.html).toContain(`<img src="${mark}" width="20" height="20" alt="PALMI"`)
          expect(m.html).toMatch(/bgcolor="#156cdd"[^>]*><img src=/)
          expect(m.html).not.toMatch(/pulsemyit|aidalinfo/i)
        }
      }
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
  it('fichier du signe : PNG servi par la console, au chemin exempté des listes d’IP (#138)', () => {
    expect(BRAND_MARK_PATH).toBe('/email/rmm-hub.png')
    const png = readFileSync(fileURLToPath(new URL(`../../public${BRAND_MARK_PATH}`, import.meta.url)))
    expect(png.subarray(0, 8).toString('hex')).toBe('89504e470d0a1a0a')
    // 60×60 (IHDR), affiché en 20×20.
    expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([60, 60])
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
