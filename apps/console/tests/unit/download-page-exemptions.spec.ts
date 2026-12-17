// Page publique de téléchargement Android (ADR 0027) : la console (download-page-exemptions.ts) et Caddy
// (`@denied` du Caddyfile) exemptent les MÊMES chemins de la liste d'IP de l'instance. Le comportement de
// Caddy lui-même (chemin nettoyé avant le test) est vérifié par deploy/compose/caddy/test-proxy.sh.
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

import { BRAND_MARK_PATH } from '../../server/lib/email/brand-mark'
import { DOWNLOAD_PAGE_IP_EXEMPT_PATHS, LEAD_IP_EXEMPT_PATHS, DOWNLOAD_PAGE_IP_EXEMPT_PATTERNS, DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES } from '../../server/lib/download-page-exemptions'

const CADDYFILE = fileURLToPath(new URL('../../../../deploy/compose/caddy/Caddyfile', import.meta.url))

function deniedLines(): string[] {
  const text = readFileSync(CADDYFILE, 'utf8')
  const block = text.slice(text.indexOf('@denied {'), text.indexOf('handle @denied'))
  return block.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('not '))
}

const SLUG = 'AbCdEfGhIjKlMnOpQrStUvWxYz012-_9'
const APK = `rmm_apk_${'a'.repeat(40)}-_Z`
const SAMPLES = [
  `/d/${SLUG}`,
  `/api/v1/download-pages/${SLUG}`,
  `/api/v1/download-pages/${SLUG}/link`,
  `/api/v1/agent-downloads/${APK}`,
  `/d/${SLUG}/link`,
  `/d/${SLUG}x`,
  `/D/${SLUG}`,
  `/api/v1/download-pages/${SLUG}/x`,
  `/api/v1/download-page`,
  `/api/v1/download-page/regenerate`,
  `/api/v1/agent-downloads/rmm_pkg_${'a'.repeat(43)}`,
  `/x/d/${SLUG}`,
]

describe('exemptions de la page de téléchargement : console et Caddyfile alignés', () => {
  it('le motif de Caddy accepte et refuse les mêmes chemins que celui de la console', () => {
    const line = deniedLines().find((l) => l.startsWith('not path_regexp '))
    expect(line).toBeDefined()
    const caddy = new RegExp(line!.slice('not path_regexp '.length))
    for (const path of SAMPLES) {
      expect(caddy.test(path), path).toBe(DOWNLOAD_PAGE_IP_EXEMPT_PATTERNS.some((re) => re.test(path)))
    }
    expect(SAMPLES.filter((p) => caddy.test(p))).toHaveLength(4)
  })

  it('fichiers de l’interface : mêmes préfixes et même icône', () => {
    const line = deniedLines().find((l) => l.startsWith('not path /favicon.svg'))
    expect(line?.split(/\s+/).slice(2).sort()).toEqual([...DOWNLOAD_PAGE_IP_EXEMPT_PATHS, ...DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES.map((p) => `${p}/*`)].sort())
  })

  it('signe des courriels (#138) : même chemin exact, sur sa propre ligne', () => {
    expect(deniedLines()).toContain(`not path ${BRAND_MARK_PATH}`)
  })

  it('formulaires du site (#205) : même chemin exact, sur sa propre ligne', () => {
    expect(deniedLines()).toContain(`not path ${LEAD_IP_EXEMPT_PATHS.join(' ')}`)
  })
})
