// Journal d'accès de Caddy (deploy/compose/caddy/Caddyfile) : le filtre `request>uri regexp` masque les
// jetons portés par l'URI (réinitialisation, vérification d'adresse, invitation). Ce test lit la VRAIE
// ligne du Caddyfile et applique son expression (RE2 côté Caddy ; l'expression n'utilise que des
// constructions de même sens en JavaScript). Le comportement de Caddy lui-même est vérifié par
// deploy/compose/caddy/test-proxy.sh (cible `check` de l'image, workflow images.yml).
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

const CADDYFILE = fileURLToPath(new URL('../../../../deploy/compose/caddy/Caddyfile', import.meta.url))

function uriFilter(): { pattern: RegExp; replacement: string } {
  const line = readFileSync(CADDYFILE, 'utf8')
    .split('\n')
    .map((l) => l.trim())
    .find((l) => l.startsWith('request>uri regexp '))
  if (!line) throw new Error('Caddyfile : filtre « request>uri regexp » absent')
  const match = /^request>uri regexp "([^"]+)" "([^"]+)"$/.exec(line)
  if (!match) throw new Error(`Caddyfile : filtre illisible : ${line}`)
  const [, source = '', replacement = ''] = match
  const insensitive = source.startsWith('(?i)')
  return {
    pattern: new RegExp(insensitive ? source.slice(4) : source, insensitive ? 'gi' : 'g'),
    // Syntaxe de Go (`${1}`) vers celle de JavaScript (`$1`) ; un groupe absent vaut '' dans les deux.
    replacement: replacement.replace(/\$\{(\d+)\}/g, '$$$1'),
  }
}

describe('Caddyfile : URI du journal d’accès', () => {
  const { pattern, replacement } = uriFilter()
  const mask = (uri: string) => uri.replace(pattern, replacement)
  const secret = 'jeton-temoin-5f3a9c'

  it('masque les trois formes de jeton', () => {
    expect(mask(`/api/auth/reset-password/${secret}?callbackURL=%2Freset-password`)).toBe('/api/auth/reset-password/REDACTED?callbackURL=%2Freset-password')
    expect(mask(`/reset-password?token=${secret}`)).toBe('/reset-password?token=REDACTED')
    expect(mask(`/api/auth/verify-email?token=${secret}&callbackURL=%2F`)).toBe('/api/auth/verify-email?token=REDACTED&callbackURL=%2F')
    expect(mask(`/api/auth/verify-email?callbackURL=%2F&token=${secret}`)).toBe('/api/auth/verify-email?callbackURL=%2F&token=REDACTED')
    expect(mask(`/invitation/${secret}`)).toBe('/invitation/REDACTED')
    expect(mask(`/api/auth/RESET%2Dpassword/${secret}`)).toBe('/api/auth/RESET%2Dpassword/REDACTED')
  })

  it("masque l'identifiant et la clé d'une invitation (issue #8)", () => {
    expect(mask(`/invitation/${secret}?k=${secret}`)).toBe('/invitation/REDACTED?k=REDACTED')
    expect(mask(`/api/console/invitations/${secret}?k=${secret}`)).toBe('/api/console/invitations/REDACTED?k=REDACTED')
    expect(mask(`/login?redirect=%2Finvitation%2Fx&k=${secret}`)).toBe('/login?redirect=%2Finvitation%2Fx&k=REDACTED')
  })

  it('masque les liens à capacité de la page de téléchargement Android (issue #20)', () => {
    const slug = 'AbCdEfGhIjKlMnOpQrStUvWxYz012-_9'
    const apk = 'rmm_apk_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-_Z'
    expect(mask(`/d/${slug}`)).toBe('/d/REDACTED')
    expect(mask(`/api/v1/download-pages/${slug}/link`)).toBe('/api/v1/download-pages/REDACTED/link')
    expect(mask(`/api/v1/agent-downloads/${apk}`)).toBe('/api/v1/agent-downloads/rmm_apk_REDACTED')
  })

  it("masque le code d'autorisation OAuth de l'URI (issue #102)", () => {
    expect(mask(`/api/auth/oauth2/callback?code=${secret}&state=s`)).toBe('/api/auth/oauth2/callback?code=REDACTED&state=s')
  })

  it('retire Location des en-têtes de réponse, qui porte le jeton de réinitialisation (issue #102)', () => {
    expect(readFileSync(CADDYFILE, 'utf8')).toMatch(/^\s*resp_headers>Location delete$/m)
  })

  it('laisse intactes les autres URI', () => {
    for (const uri of ['/', '/api/v1/machines?page=2', '/reset-password', '/settings/billing?tokens=1', '/api/auth/get-session', '/api/v1/download-page', '/dashboard/x', '/api/v1/machines?codes=1']) {
      expect(mask(uri)).toBe(uri)
    }
  })

  it('retire Referer, qui recopierait une URL à jeton', () => {
    expect(readFileSync(CADDYFILE, 'utf8')).toMatch(/^\s*request>headers>Referer delete$/m)
  })
})
