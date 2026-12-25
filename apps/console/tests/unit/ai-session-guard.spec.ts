// Garde des sessions d'agent IA sur les routes Nitro (issue #298, suite de #105) : refus par défaut de toute
// écriture de `/api/console/**`, exceptions écrites, échec fermé, audit de chaque refus ; inventaire : une
// route Nitro d'écriture ajoutée sous `server/api/console/` est gardée ou listée en exception, jamais ni l'un
// ni l'autre. Le parcours sur PostgreSQL et Better Auth réels est dans tests/integration/console-securite.spec.ts.
import { readdirSync } from 'node:fs'
import { join, relative, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

import { createApp, createRouter, defineEventHandler, toWebHandler } from 'h3'
import type { Pool } from 'pg'
import { describe, expect, it } from 'vitest'

import { AI_SESSION_PERMITTED_CONSOLE_ROUTES, createAiSessionGuardHandler, isConsoleRouteGuarded } from '../../server/lib/ai-session-guard'
import { AI_SESSION_REFUSAL_ACTION, createMemoryAuditSink } from '../../server/lib/audit'
import type { Auth } from '../../server/lib/auth'

const root = fileURLToPath(new URL('../..', import.meta.url))

describe('#298 : routes gardées', () => {
  it('toute écriture de /api/console/**, chemin normalisé ; lectures et routes publiques non', () => {
    expect(isConsoleRouteGuarded('POST', '/api/console/onboarding')).toBe(true)
    expect(isConsoleRouteGuarded('POST', '/api/console/onboarding/onb_1/contract')).toBe(true)
    expect(isConsoleRouteGuarded('POST', '/api/console/onboarding-reviews/onb_1')).toBe(true)
    expect(isConsoleRouteGuarded('PUT', '/api/console/une-route-ajoutee-plus-tard')).toBe(true)
    expect(isConsoleRouteGuarded('post', '/%61pi/console/onboarding')).toBe(true)
    expect(isConsoleRouteGuarded('POST', '//api/console/./onboarding?x=1')).toBe(true)
    expect(isConsoleRouteGuarded('POST', '/api/public/../console/onboarding')).toBe(true)
    expect(isConsoleRouteGuarded('POST', '/api/console/%zz')).toBe(true)
    expect(isConsoleRouteGuarded('GET', '/api/console/onboarding')).toBe(false)
    expect(isConsoleRouteGuarded('HEAD', '/api/console/onboarding')).toBe(false)
    expect(isConsoleRouteGuarded('OPTIONS', '/api/console/onboarding')).toBe(false)
    expect(isConsoleRouteGuarded('POST', '/api/public/lead')).toBe(false)
    // Better Auth a sa propre garde (auth.ts, crochet `before`).
    expect(isConsoleRouteGuarded('POST', '/api/auth/organization/invite-member')).toBe(false)
  })
  it('exception écrite : révoquer un client MCP retire un accès', () => {
    expect(isConsoleRouteGuarded('DELETE', '/api/console/mcp-clients/client-1')).toBe(false)
    expect(isConsoleRouteGuarded('POST', '/api/console/mcp-clients/client-1')).toBe(true)
    expect(isConsoleRouteGuarded('DELETE', '/api/console/mcp-clients/client-1/autre')).toBe(true)
  })

  it('inventaire : chaque route Nitro d’écriture de server/api/console est gardée ou listée en exception', () => {
    const dir = join(root, 'server/api/console')
    const files = readdirSync(dir, { recursive: true, withFileTypes: true }).filter((e) => e.isFile() && e.name.endsWith('.ts'))
    const writes: { method: string; path: string }[] = []
    for (const entry of files) {
      const rel = relative(dir, join(entry.parentPath, entry.name)).split(sep).join('/')
      const match = /^(.*?)(?:\.(get|post|put|patch|delete|head|options))?\.ts$/.exec(rel)
      if (!match) continue
      const method = (match[2] ?? 'post').toUpperCase() // sans suffixe : toute méthode, donc une écriture
      if (['GET', 'HEAD', 'OPTIONS'].includes(method)) continue
      const route = `/api/console/${(match[1] ?? '').replace(/(^|\/)index$/, '').replace(/\[\.\.\.[^\]]+\]/g, 'x').replace(/\[[^\]]+\]/g, 'x')}`.replace(/\/$/, '')
      writes.push({ method, path: route })
    }
    expect(writes.length, 'routes d’écriture trouvées').toBeGreaterThanOrEqual(6)
    const unguarded = writes.filter((w) => !isConsoleRouteGuarded(w.method, w.path))
    const permitted = unguarded.filter((w) => AI_SESSION_PERMITTED_CONSOLE_ROUTES.some((p) => p.method === w.method && p.pattern.test(w.path)))
    expect(unguarded).toEqual(permitted)
    // Les exceptions écrites existent encore (pas d'exception orpheline).
    for (const p of AI_SESSION_PERMITTED_CONSOLE_ROUTES) expect(writes.some((w) => w.method === p.method && p.pattern.test(w.path)), p.reason).toBe(true)
  })
})

describe('#298 : middleware', () => {
  const user = { id: 'user-1', email: 'personne@exemple.test' }
  function mount(options: { session?: boolean; open?: boolean | 'error'; impersonatedBy?: string; account?: { email: string; name: string } | 'error' }) {
    const audit = createMemoryAuditSink()
    const writes: string[] = []
    const auth = { api: { getSession: async () => (options.session === false ? null : { user, session: { impersonatedBy: options.impersonatedBy ?? null } }) } } as unknown as Auth
    const guard = createAiSessionGuardHandler({
      auth: () => auth,
      pool: () =>
        ({
          async query() {
            if (options.account === 'error') throw new Error('base indisponible')
            return { rows: options.account ? [options.account] : [] }
          },
        }) as unknown as Pool,
      aiSessions: () => ({
        async openFor(userId: string) {
          if (options.open === 'error') throw new Error('base indisponible')
          return userId === user.id && options.open === true
        },
      }),
      audit: () => audit,
    })
    const router = createRouter()
    router.post('/api/console/onboarding', defineEventHandler(() => (writes.push('start'), { ok: true })))
    router.get('/api/console/onboarding', defineEventHandler(() => ({ list: [] })))
    router.delete('/api/console/mcp-clients/:id', defineEventHandler(() => (writes.push('revoke'), { ok: true })))
    const app = createApp()
    app.use(guard)
    app.use(router)
    const web = toWebHandler(app)
    const send = async (method: string, path: string) => {
      const res = await web(new Request(`http://localhost:3000${path}`, { method, headers: { 'x-rmm-client-ip': '198.51.100.4' } }))
      const text = await res.text()
      return { status: res.status, json: text ? JSON.parse(text) : null }
    }
    return { send, audit, writes }
  }

  it('session d’agent IA ouverte : écriture refusée (409 AI_SESSION_OPEN), rien n’est exécuté, refus audité', async () => {
    const { send, audit, writes } = mount({ open: true })
    const res = await send('POST', '/api/console/onboarding')
    expect([res.status, res.json?.data?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    expect(writes).toEqual([])
    expect(audit.entries).toHaveLength(1)
    expect(audit.entries[0]).toMatchObject({
      action: AI_SESSION_REFUSAL_ACTION,
      result: 'denied',
      actor: { userId: user.id },
      ip: '198.51.100.4',
      details: { path: '/api/console/onboarding', method: 'POST', error: 'AI_SESSION_OPEN' },
    })
    expect(audit.entries[0]?.details).not.toHaveProperty('impersonatedBy')
    // Lecture et exception écrite : permises.
    expect((await send('GET', '/api/console/onboarding')).status).toBe(200)
    expect((await send('DELETE', '/api/console/mcp-clients/c1')).status).toBe(200)
    expect(writes).toEqual(['revoke'])
  })

  it("sous l'identité d'un membre : le refus porte l'administrateur réel et le membre représenté", async () => {
    for (const open of [true, 'error'] as const) {
      const { send, audit, writes } = mount({ open, impersonatedBy: 'admin-1', account: { email: 'admin@exemple.test', name: 'Admin' } })
      expect((await send('POST', '/api/console/onboarding')).status).toBe(open === true ? 409 : 503)
      expect(writes).toEqual([])
      expect(audit.entries).toHaveLength(1)
      expect(audit.entries[0]).toMatchObject({ actor: { userId: 'admin-1', email: 'admin@exemple.test' }, details: { impersonatedBy: 'admin-1', impersonatedUserId: user.id } })
    }
  })

  it("compte de l'administrateur illisible ou supprimé : le refus reste audité à son identifiant, jamais au nom du membre", async () => {
    for (const account of ['error', undefined] as const) {
      const { send, audit } = mount({ open: true, impersonatedBy: 'admin-1', account })
      expect((await send('POST', '/api/console/onboarding')).status).toBe(409)
      expect(audit.entries[0]).toMatchObject({ actor: { userId: 'admin-1', email: null }, details: { impersonatedUserId: user.id } })
    }
  })

  it('état illisible : 503 (échec fermé), rien n’est exécuté', async () => {
    const { send, writes, audit } = mount({ open: 'error' })
    const res = await send('POST', '/api/console/onboarding')
    expect([res.status, res.json?.data?.code]).toEqual([503, 'AI_SESSION_STATE_UNAVAILABLE'])
    expect(writes).toEqual([])
    expect(audit.entries[0]).toMatchObject({ result: 'failure', details: { error: 'AI_SESSION_STATE_UNAVAILABLE' } })
  })

  it('sans session d’agent IA, ou sans session de console : la route s’exécute (elle contrôle elle-même la session)', async () => {
    const closed = mount({ open: false })
    expect((await closed.send('POST', '/api/console/onboarding')).status).toBe(200)
    expect(closed.writes).toEqual(['start'])
    const anonymous = mount({ session: false, open: true })
    expect((await anonymous.send('POST', '/api/console/onboarding')).status).toBe(200)
    expect(closed.audit.entries).toEqual([])
  })
})
