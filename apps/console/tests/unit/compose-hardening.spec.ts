// Installation Compose (deploy/compose) : profil d'exécution durci de chaque service (issue #36) et
// exclusion des secrets d'exploitation du contexte Docker de Caddy et de git (issue #37). Ces tests lisent
// les VRAIS fichiers ; `docker compose config` les valide en plus dans la cible `check` du Dockerfile de
// Caddy (workflow deploiement.yml).
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'
import { parse } from 'yaml'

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
