// CLI d'amorçage (lot 7), sans base : validation du fichier déclaratif et refus des secrets en argument.
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

import { ConfigFileError, loadBootstrapSpec, parseBootstrapSpec } from '../../server/lib/cli/bootstrap-config'
import { enrollmentTokenHash, generateEnrollmentToken, normalizeCidr } from '../../server/lib/cli/operations'
import { findSecretArgument } from '../../server/lib/cli/secrets'

const base = () => ({
  admin: { email: 'Admin@Example.com', name: 'Admin', password: { from: 'stdin' } },
  organizations: [
    {
      slug: 'interne',
      name: 'Interne',
      internal: true,
      groups: [{ name: 'Postes' }],
      enrollmentTokens: [{ group: 'Postes', label: 'Initial', output: '/amorcage/jeton' }],
    },
  ],
})

describe('fichier d’amorçage', () => {
  it("le modèle de la documentation (deploy/compose/amorcage.example.yml) est valide", () => {
    const spec = loadBootstrapSpec(fileURLToPath(new URL('../../../../deploy/compose/amorcage.example.yml', import.meta.url)))
    expect(spec.admin.password).toEqual({ from: 'stdin' })
    expect(spec.organizations.map((o) => [o.slug, o.internal])).toEqual([['interne', true], ['cabinet-dupont', false]])
    expect(spec.organizations.flatMap((o) => o.enrollmentTokens.map((t) => t.output))).toHaveLength(3)
  })

  it('accepte un fichier valide et applique les valeurs par défaut', () => {
    const spec = parseBootstrapSpec(base())
    expect(spec.admin.email).toBe('admin@example.com')
    expect(spec.organizations[0]?.groups[0]?.consentMode).toBe('prompt')
    expect(spec.organizations[0]?.enrollmentTokens[0]).toMatchObject({ validDays: 7, maxUses: 50 })
  })

  it.each([
    ['mot de passe en clair', (c: any) => (c.admin.password = 'en-clair-123456'), 'ne s\'écrit jamais'],
    ['clé inconnue', (c: any) => (c.organizations[0].plan = 'gold'), 'clé inconnue'],
    ['deux organisations internes', (c: any) => c.organizations.push({ slug: 'autre', name: 'Autre', internal: true }), 'une seule organisation interne'],
    ['groupe non déclaré', (c: any) => (c.organizations[0].enrollmentTokens[0].group = 'Serveurs'), 'non déclaré'],
    ['validité au-delà de 30 jours', (c: any) => (c.organizations[0].enrollmentTokens[0].validDays = 31), 'entier de 1 à 30'],
    ['deux sources sur stdin', (c: any) => (c.organizations[0].members = [{ email: 'b@example.com', name: 'B', role: 'viewer', password: { from: 'stdin' } }]), 'une seule source'],
    ['rôle inconnu', (c: any) => (c.organizations[0].members = [{ email: 'b@example.com', name: 'B', role: 'root' }]), 'owner, admin, technician ou viewer'],
    ['slug invalide', (c: any) => (c.organizations[0].slug = 'Interne Été'), 'identifiant court invalide'],
    ['même fichier de sortie deux fois', (c: any) => (c.admin.password = { from: 'generate', path: '/amorcage/jeton' }), 'désigné deux fois'],
  ])('refuse : %s', (_name, mutate, message) => {
    const config = base()
    mutate(config)
    expect(() => parseBootstrapSpec(config)).toThrow(ConfigFileError)
    expect(() => parseBootstrapSpec(config)).toThrow(message)
  })
})

describe('secrets en argument (S11)', () => {
  it.each([['--password'], ['--password=abc'], ['-p'], ['--PASSWORD'], ['--secret'], ['--token=x'], ['--mot-de-passe']])('refuse %s', (arg) => {
    expect(findSecretArgument(['admin', 'create', arg])).not.toBeNull()
  })

  it('accepte les sources autorisées et ce qui suit « -- »', () => {
    expect(findSecretArgument(['admin', 'create', '--password-stdin', '--password-file', 'f', '--generate-password', 'g'])).toBeNull()
    expect(findSecretArgument(['x', '--', '--password'])).toBeNull()
  })
})

describe('jetons et plages', () => {
  it('jeton au format de server-core : préfixe, 256 bits en base64url, empreinte SHA-256', () => {
    const token = generateEnrollmentToken()
    expect(token).toMatch(/^rmm_enr_[A-Za-z0-9_-]{43}$/)
    expect(enrollmentTokenHash(token)).toHaveLength(32)
  })

  it('normalise une adresse seule en plage', () => {
    expect(normalizeCidr('192.0.2.7')).toBe('192.0.2.7/32')
    expect(normalizeCidr('2001:db8::/32')).toBe('2001:db8::/32')
    expect(() => normalizeCidr('pas-une-ip')).toThrow('plage CIDR invalide')
  })
})
