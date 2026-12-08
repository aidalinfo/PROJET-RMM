// Écran « Serveur » (lot 11) : réservé à l'administrateur de l'instance (aucun appel sinon), indicateurs,
// services colorés selon l'échéance des certificats et l'âge de la sauvegarde, versions de l'agent.
import { mockNuxtImport, registerEndpoint } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import ServerPage from '~/pages/server/index.vue'

import { createFakeClient, fail, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, admin: ref(true), org: ref<string | null>('org00000000000000000000000000001') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useConsole', () => () => ({ isInstanceAdmin: h.admin, activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1', role: 'admin' }, session: {} } }) } }))

// Heure de la photographie : la page calcule échéances et âge de la sauvegarde par rapport à elle.
const NOW = '2026-11-30T14:00:00Z'

function status(extra: Record<string, unknown> = {}) {
  return {
    generated_at: NOW,
    server: { version: '0.2.2', started_at: '2026-11-27T12:00:00Z', uptime_seconds: 3 * 86400 + 2 * 3600, metrics_enabled: true },
    agent_plane: {
      url: 'wss://agents.exemple.fr/agent',
      certificate_sha256: 'ab'.repeat(32),
      certificate_not_before: '1975-01-01T00:00:00Z',
      certificate_not_after: '4096-01-01T00:00:00Z',
      certificate_provided: false,
      agents_connected: 41,
    },
    machines: { total: 57, online: 41, disabled: 2, enrolled_last_24h: 3, seen_last_24h: 50, organizations: 4 },
    machines_by_os: [
      { os_family: 'windows', total: 50, online: 38 },
      { os_family: 'linux', total: 6, online: 3 },
      { os_family: null, total: 1, online: 0 },
    ],
    agent_versions: [
      { version: '0.2.2', total: 45, online: 35 },
      { version: '0.2.1', total: 12, online: 6 },
    ],
    latest_agent_releases: [{ os_family: 'windows', arch: 'x86_64', version: '0.2.2', published_at: '2026-11-29T09:00:00Z' }],
    outdated_agents: 12,
    sessions: { terminal: 2, desktop: 1, files: 0, viewers: 1 },
    activity: { deployments_active: 1, installs_running: 4, campaigns_running: 1, executions_running: 3, executions_last_24h: 18 },
    storage: { configured: true, max_file_bytes: 2147483648, org_quota_bytes: 10737418240, package_files: 9, package_bytes: 734003200, agent_release_files: 4, agent_release_bytes: 41943040 },
    database: { server_version: '17.2 (Debian 17.2-1.pgdg120+1)', size_bytes: 52428800, migrations_applied: 15, migrations_embedded: 15, last_migration_version: 15, last_migration_at: '2026-11-20T08:00:00Z', pool_open: 4, pool_idle: 3, pool_max: 10 },
    backup: { last: { completed_at: '2026-11-30T03:00:00Z', name: 'rmm-20261130T030000Z', size_bytes: 104857600, packages: 9, server_version: '0.2.2' }, last_30_days: 30 },
    ...extra,
  }
}

const consoleInfo = {
  console: { version: '0.2.2', node: 'v24.1.0', uptimeSeconds: 1000, production: true, smtpConfigured: false, billingConfigured: false, mcpEnabled: true },
  accounts: { users: 12, instanceAdmins: 1, twoFactorUsers: 9, bannedUsers: 0, organizations: 5, activeSessions: 7, signInsLast24h: 6 },
  tls: { host: 'console.exemple.fr', validTo: '2026-12-10T00:00:00Z', validFrom: '2026-09-11T00:00:00Z', issuer: "Let's Encrypt — E6", trusted: true, error: null },
}
registerEndpoint('/api/console/instance', () => consoleInfo)

beforeEach(async () => {
  h.admin.value = true
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Serveur', () => {
  it('indicateurs, parc et versions de l’agent', async () => {
    h.client = createFakeClient({ 'GET /instance/status': () => ok(status()) }).client
    const w = await mount(ServerPage, { route: '/server' })
    await waitFor(() => w.find('[data-test="kpi-agents"]').exists())
    expect(w.get('[data-test="kpi-agents"]').text()).toContain('41')
    expect(w.get('[data-test="kpi-agents"]').text()).toContain('sur 57 appareils')
    expect(w.get('[data-test="kpi-sessions"]').text()).toContain('3')
    expect(w.get('[data-test="kpi-uptime"]').text()).toContain('3 j 2 h')
    expect(w.get('[data-test="kpi-version"]').text()).toContain('0.2.2')
    await waitFor(() => w.get('[data-test="server-subtitle"]').text().includes('console.exemple.fr'))
    expect(w.get('[data-test="server-subtitle"]').text()).toContain('PostgreSQL 17.2')
    expect(w.get('[data-test="server-subtitle"]').text()).toContain('Node.js 24.1.0')
    const os = w.findAll('[data-test="os-row"]').map((r) => r.text())
    expect(os[0]).toContain('Windows')
    expect(os[0]).toContain('38 en ligne / 50')
    expect(os[2]).toContain('Système inconnu')
    expect(w.findAll('[data-test="version-row"]').map((r) => r.findAll('span').map((s) => s.text()))).toEqual([
      ['0.2.2', '45', '35'],
      ['0.2.1', '12', '6'],
    ])
    expect(w.get('[data-test="latest-row"]').text()).toContain('0.2.2')
    expect(w.get('[data-test="fact-organizations"]').text()).toContain('5')
  })

  it('services : certificats, sauvegarde, SMTP, agents obsolètes', async () => {
    h.client = createFakeClient({ 'GET /instance/status': () => ok(status()) }).client
    const w = await mount(ServerPage, { route: '/server' })
    await waitFor(() => w.find('[data-test="service-consoleTls"]').exists())
    const tone = (key: string) => w.get(`[data-test="service-${key}"]`).attributes('data-tone')
    // Échéance du certificat public dans 9 jours : à surveiller.
    expect(tone('consoleTls')).toBe('warning')
    expect(w.get('[data-test="service-consoleTls"]').text()).toContain('(9 j)')
    // Certificat auto-généré du plan agent (rcgen, 4096) : sans échéance.
    expect(tone('agentTls')).toBe('ok')
    expect(w.get('[data-test="service-agentTls"]').text()).toContain('Sans échéance')
    expect(tone('backup')).toBe('ok')
    expect(tone('smtp')).toBe('warning')
    expect(tone('outdated')).toBe('warning')
    expect(w.get('[data-test="service-outdated"]').text()).toContain('12 à mettre à jour')
    expect(tone('database')).toBe('ok')
  })

  it('aucune sauvegarde déclarée, migrations en attente', async () => {
    const s = status({ backup: { last: null, last_30_days: 0 } })
    s.database.migrations_applied = 14
    h.client = createFakeClient({ 'GET /instance/status': () => ok(s) }).client
    const w = await mount(ServerPage, { route: '/server' })
    await waitFor(() => w.find('[data-test="service-backup"]').exists())
    expect(w.get('[data-test="service-backup"]').attributes('data-tone')).toBe('danger')
    expect(w.get('[data-test="service-backup"]').text()).toContain('Aucune sauvegarde déclarée')
    expect(w.get('[data-test="service-database"]').attributes('data-tone')).toBe('warning')
  })

  it('erreur de l’API : message et nouvel essai', async () => {
    h.client = createFakeClient({ 'GET /instance/status': () => fail(403, 'forbidden') }).client
    const w = await mount(ServerPage, { route: '/server' })
    await waitFor(() => w.find('[data-test="load-error"]').exists())
    expect(w.get('[data-test="load-error"]').text()).toContain('L’état du serveur n’a pas pu être lu.')
  })

  it('hors administrateur de l’instance : écran refusé, aucun appel', async () => {
    h.admin.value = false
    const fake = createFakeClient({ 'GET /instance/status': () => ok(status()) })
    h.client = fake.client
    const w = await mount(ServerPage, { route: '/server' })
    expect(w.find('[data-test="forbidden"]').exists()).toBe(true)
    expect(fake.calls).toHaveLength(0)
  })
})
