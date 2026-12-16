// Installation Compose (deploy/compose) : profil d'exécution durci de chaque service (issue #36) et
// exclusion des secrets d'exploitation du contexte Docker de Caddy et de git (issue #37), réseau en double
// pile qui garde l'adresse réelle des clients IPv6 (issue #9). Ces tests lisent
// les VRAIS fichiers ; `docker compose config` les valide en plus dans la cible `check` du Dockerfile de
// Caddy (workflow deploiement.yml).
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import ipaddr from 'ipaddr.js'
import { describe, expect, it } from 'vitest'
import { parse } from 'yaml'

import { loadIpFilterConfig, resolveClientIp } from '../../server/lib/ip-filter'

const file = (path: string) => fileURLToPath(new URL(`../../../../${path}`, import.meta.url))

interface ComposeService {
  environment?: Record<string, string>
  depends_on?: Record<string, { condition: string }>
  cap_drop?: string[]
  cap_add?: string[]
  security_opt?: string[]
  read_only?: boolean
  tmpfs?: string[]
  pids_limit?: number
  mem_limit?: string
}

function services(): Record<string, ComposeService> {
  const doc = parse(readFileSync(file('deploy/compose/docker-compose.yml'), 'utf8'), { merge: true }) as {
    services: Record<string, ComposeService>
  }
  return doc.services
}

describe('docker-compose.yml : profil d’exécution (issue #36)', () => {
  const all = services()

  it('couvre les sept services', () => {
    expect(Object.keys(all).sort()).toEqual(['caddy', 'console', 'console-admin', 'console-migrate', 'db', 'db-roles', 'rmm-server'])
  })

  it.each(Object.keys(all))('%s : aucune capacité par défaut, pas de gain de privilège, racine en lecture seule, bornes', (name) => {
    const svc = all[name] ?? {}
    expect(svc.cap_drop).toEqual(['ALL'])
    expect(svc.security_opt).toContain('no-new-privileges:true')
    expect(svc.read_only).toBe(true)
    expect(svc.tmpfs).toContain('/tmp')
    expect(svc.pids_limit).toBeGreaterThan(0)
    expect(svc.mem_limit).toMatch(/^(\$\{RMM_[A-Z]+_MEM_LIMIT:-\d+[mg]\}|\d+[mg])$/)
  })

  it('ne rend que les capacités nécessaires', () => {
    expect(all.caddy?.cap_add).toEqual(['NET_BIND_SERVICE'])
    expect(all.db?.cap_add).toEqual(['CHOWN', 'DAC_OVERRIDE', 'FOWNER', 'SETGID', 'SETUID'])
    expect(all.db?.tmpfs).toContain('/var/run/postgresql')
    for (const name of ['rmm-server', 'console', 'console-migrate', 'console-admin', 'db-roles']) {
      expect(all[name]?.cap_add, name).toBeUndefined()
    }
  })
})

describe('docker-compose.yml : rôles PostgreSQL (issue #22)', () => {
  const all = services()
  const user = (name: string, variable = 'DATABASE_URL') => /^postgres:\/\/([^:]+):/.exec(all[name]?.environment?.[variable] ?? '')?.[1]

  it('rmm-server se connecte avec rmm_server, sans accès au schéma auth ; la console garde rmm', () => {
    expect(user('rmm-server')).toBe('rmm_server')
    for (const name of ['console', 'console-migrate', 'console-admin']) expect(user(name), name).toBe('rmm')
  })

  it('la console lit et écrit les tables du parc avec rmm_console_data, jamais avec rmm', () => {
    for (const name of ['console', 'console-admin']) expect(user(name, 'RMM_DATA_DATABASE_URL'), name).toBe('rmm_console_data')
    // console-migrate ne touche que le schéma auth : pas d'URL des tables du parc.
    expect(all['console-migrate']?.environment?.RMM_DATA_DATABASE_URL).toBeUndefined()
    expect(all['rmm-server']?.environment?.RMM_DATA_DATABASE_URL).toBeUndefined()
  })

  it('les rôles sont appliqués avant rmm-server et les migrations de la console', () => {
    for (const name of ['rmm-server', 'console-migrate']) {
      expect(all[name]?.depends_on?.['db-roles']?.condition, name).toBe('service_completed_successfully')
    }
    expect(all['db-roles']?.environment?.RMM_DB_SERVER_PASSWORD).toMatch(/^\$\{RMM_DB_SERVER_PASSWORD:\?/)
    expect(all['db-roles']?.environment?.RMM_DB_CONSOLE_DATA_PASSWORD).toMatch(/^\$\{RMM_DB_CONSOLE_DATA_PASSWORD:\?/)
  })
})

describe('docker-compose.yml : réseau en double pile, adresse réelle des clients IPv6 (issue #9)', () => {
  // Sur un réseau IPv4 seul, un port publié aussi sur `::` ferait passer les clients IPv6 par docker-proxy,
  // qui les ré-émet depuis la passerelle du pont : Caddy les verrait tous sous cette adresse (liste d'IP
  // S14, X-Forwarded-For, audit, limites de débit, en-tête PROXY v2 des agents). Le réseau est donc en
  // double pile, et les adresses IPv6 fixes de Caddy restent les seuls proxys de confiance : sinon les
  // agents seraient refusés (PROXY v2 exigé d'un proxy de confiance) et X-Forwarded-For ignoré.
  interface Net {
    enable_ipv6?: boolean
    ipam?: { config?: { subnet: string }[] }
  }
  interface Svc {
    ports?: unknown[]
    environment?: Record<string, string>
    networks?: Record<string, { ipv4_address?: string; ipv6_address?: string }>
  }
  const doc = parse(readFileSync(file('deploy/compose/docker-compose.yml'), 'utf8'), { merge: true }) as {
    services: Record<string, Svc>
    networks: Record<string, Net>
  }
  // Interpolation des valeurs par défaut `${VAR:-défaut}` (les variables de .env ne sont pas posées ici).
  const interpolate = (value: string) => value.replace(/\$\{[A-Z0-9_]+:-([^}]*)\}/g, '$1')
  const V4 = '172.30.0'
  const V6 = 'fd72:6d6d:0:0'
  const address = (name: string) => doc.services[name]?.networks?.rmm
  const subnets = (doc.networks.rmm?.ipam?.config ?? []).map((entry) => interpolate(entry.subnet))

  it('le réseau rmm est en double pile, sous-réseau ULA /64 réglable par RMM_NETWORK_PREFIX_V6', () => {
    expect(doc.networks.rmm?.enable_ipv6).toBe(true)
    expect(subnets).toEqual([`${V4}.0/24`, `${V6}::/64`])
    expect(doc.networks.rmm?.ipam?.config?.[1]?.subnet).toBe('${RMM_NETWORK_PREFIX_V6:-fd72:6d6d:0:0}::/64')
    const ula = ipaddr.parseCIDR(subnets[1] ?? '')
    expect(ula[0].range()).toBe('uniqueLocal')
  })

  it.each([
    ['caddy', '10'],
    ['db', '20'],
    ['rmm-server', '30'],
    ['console', '40'],
  ])('%s : adresses fixes IPv4 et IPv6 (.%s)', (name, host) => {
    expect(interpolate(address(name)?.ipv4_address ?? '')).toBe(`${V4}.${host}`)
    expect(interpolate(address(name)?.ipv6_address ?? '')).toBe(`${V6}::${host}`)
  })

  it.each(['rmm-server', 'console'])('%s : les deux adresses de Caddy, et elles seules, sont de confiance', (name) => {
    const raw = doc.services[name]?.environment?.RMM_TRUSTED_PROXIES ?? ''
    // Virgules : seul séparateur lu par rmm-server (TrustedProxies::parse), la console accepte aussi.
    expect(interpolate(raw)).toBe(`${interpolate(address('caddy')?.ipv4_address ?? '')}/32,${interpolate(address('caddy')?.ipv6_address ?? '')}/128`)
  })

  it('console : X-Forwarded-For lu de Caddy en IPv6, ignoré de la passerelle du pont et de tout autre pair', () => {
    const { trustedProxies } = loadIpFilterConfig({ RMM_TRUSTED_PROXIES: interpolate(doc.services.console?.environment?.RMM_TRUSTED_PROXIES ?? '') })
    const client = '2001:db8::7'
    expect(resolveClientIp(`${V6}::10`, client, trustedProxies)?.toString()).toBe(client)
    expect(resolveClientIp(`::ffff:${V4}.10`, client, trustedProxies)?.toString()).toBe(client)
    // Passerelle IPv6 du pont (ce que docker-proxy ferait voir), autre conteneur : leur adresse vaut.
    expect(resolveClientIp(`${V6}::1`, client, trustedProxies)?.toString()).toBe(`${V6.replace(/:0:0$/, '')}::1`)
    expect(resolveClientIp(`${V6}::30`, client, trustedProxies)?.toString()).toBe(`${V6.replace(/:0:0$/, '')}::30`)
    expect(resolveClientIp(`${V4}.1`, client, trustedProxies)?.toString()).toBe(`${V4}.1`)
  })

  it('console : liste restreinte, rmm-server garde l’accès au JWKS en IPv4 comme en IPv6', () => {
    const raw = doc.services.console?.environment?.RMM_CONSOLE_ALLOWED_CIDRS ?? ''
    expect(raw).toMatch(/^\$\{RMM_CONSOLE_ALLOWED_CIDRS:\+\$\{RMM_CONSOLE_ALLOWED_CIDRS\} /)
    const added = interpolate(raw.replace(/^\$\{RMM_CONSOLE_ALLOWED_CIDRS:\+\$\{RMM_CONSOLE_ALLOWED_CIDRS\} (.*)\}$/, '$1'))
    expect(added).toBe(`${V4}.30/32 ${V6}::30/128`)
  })

  it('repli réseau IPv4 seul (docker-compose.ipv4.yml) : plus aucune adresse IPv6, publication sur 0.0.0.0', () => {
    // `!reset` et `!override` sont des étiquettes de Docker Compose : lues ici comme leur valeur brute.
    const ipv4 = parse(readFileSync(file('deploy/compose/docker-compose.ipv4.yml'), 'utf8'), { logLevel: 'error' }) as {
      services: Record<string, Svc>
      networks: Record<string, Net>
    }
    expect(ipv4.networks.rmm?.enable_ipv6).toBe(false)
    expect((ipv4.networks.rmm?.ipam?.config ?? []).map((entry) => interpolate(entry.subnet))).toEqual([`${V4}.0/24`])
    const withV6 = Object.keys(doc.services).filter((name) => address(name)?.ipv6_address)
    expect(withV6.sort()).toEqual(['caddy', 'console', 'db', 'rmm-server'])
    for (const name of withV6) {
      const rmm = ipv4.services[name]?.networks?.rmm
      expect(rmm && 'ipv6_address' in rmm, name).toBe(true)
      // `!reset null` : étiquette inconnue de la bibliothèque yaml, valeur gardée en texte.
      expect(String(rmm?.ipv6_address), name).toBe('null')
    }
    expect(readFileSync(file('deploy/compose/docker-compose.ipv4.yml'), 'utf8').match(/ipv6_address: !reset null$/gm)).toHaveLength(withV6.length)
    expect(ipv4.services.caddy?.ports).toEqual(['0.0.0.0:${RMM_HTTP_PORT:-80}:80/tcp', '0.0.0.0:${RMM_HTTPS_PORT:-443}:443/tcp'])
  })

  it('Caddy publie 80 et 443 sur toutes les adresses de l’hôte (repli IPv4 seul : RMM_HTTP_PORT=0.0.0.0:80)', () => {
    const published = Object.entries(doc.services).flatMap(([name, svc]) => (svc.ports ?? []).map((port) => `${name} ${String(port)}`))
    expect(published).toEqual(['caddy ${RMM_HTTP_PORT:-80}:80/tcp', 'caddy ${RMM_HTTPS_PORT:-443}:443/tcp'])
  })
})

/**
 * Règles d'exclusion au format .dockerignore / .gitignore réduit à ce que ces fichiers utilisent : la
 * DERNIÈRE règle qui correspond l'emporte, `!` réintègre, `*` ne traverse pas `/`, `dir/` exclut un
 * répertoire et son contenu.
 */
function isIgnored(rules: string, path: string): boolean {
  let ignored = false
  for (const raw of rules.split('\n')) {
    const line = raw.trim()
    if (line === '' || line.startsWith('#')) continue
    const negate = line.startsWith('!')
    const pattern = negate ? line.slice(1) : line
    const dir = pattern.endsWith('/')
    const body = (dir ? pattern.slice(0, -1) : pattern).replace(/[.+?^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '[^/]*')
    const re = new RegExp(`(^|/)${body}${dir ? '/' : '(/|$)'}`)
    if (re.test(path)) ignored = !negate
  }
  return ignored
}

describe('secrets d’exploitation hors du contexte Docker et de git (issue #37)', () => {
  const dockerignore = readFileSync(file('deploy/compose/caddy/Dockerfile.dockerignore'), 'utf8')
  const gitignore = readFileSync(file('.gitignore'), 'utf8')

  it('le contexte de Caddy exclut .env, ses copies, l’amorçage et les sauvegardes', () => {
    for (const path of ['.env', '.env.avant-restauration', '.env.restauration', 'prod.env', 'amorcage/amorcage.yml', 'amorcage/jeton.txt', 'backups/rmm-x/base.dump.age']) {
      expect(isIgnored(dockerignore, path), path).toBe(true)
    }
  })

  it('le contexte de Caddy garde les modèles et ce que la vérification lit', () => {
    for (const path of ['.env.example', '.env.local.example', 'docker-compose.yml', 'caddy/Caddyfile', 'amorcage.example.yml']) {
      expect(isIgnored(dockerignore, path), path).toBe(false)
    }
  })

  it('git ignore .env.avant-restauration mais garde les modèles', () => {
    expect(isIgnored(gitignore, 'deploy/compose/.env.avant-restauration')).toBe(true)
    expect(isIgnored(gitignore, 'deploy/compose/.env')).toBe(true)
    expect(isIgnored(gitignore, 'deploy/compose/.env.example')).toBe(false)
    expect(isIgnored(gitignore, 'deploy/compose/.env.local.example')).toBe(false)
  })
})
