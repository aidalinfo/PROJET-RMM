// Actions des agents IA (MCP v2, spec 2026-11-30-mcp-v2-actions §4.6 et §4.8) : écran de validation
// (script intégral numéroté et empreinte, contexte SYSTEM en évidence, justification étiquetée, appareils
// hors ligne, ré-authentification, bascule d'organisation par `?org=`, refus avec motif, lecture seule
// pour un autre membre), liste sans validation groupée, compteur du menu, origine d'une exécution ;
// session de dépannage visuel (prise en main exigée, consentement du poste, arrêt par la personne).
import { mockNuxtImport, registerEndpoint } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h as hyper, nextTick } from 'vue'

import ExecutionAiOrigin from '~/components/ExecutionAiOrigin.vue'
import AiActionPage from '~/pages/ai-actions/[id].vue'
import AiActionsPage from '~/pages/ai-actions/index.vue'
import { sha256Hex } from '~/utils/sha256'

import { createFakeClient, fail, ok, ORG, mount, resetApp, settle, waitFor } from './helpers'

const OTHER_ORG = 'org00000000000000000000000000002'
const STRANGER_ORG = 'org00000000000000000000000000009'
const REQ = 'a1a1a1a1-0000-4000-8000-000000000001'
const EXEC = 'e1e1e1e1-0000-4000-8000-000000000001'
const ME = 'user0000000000000000000000000001'
const COLLEAGUE = 'user0000000000000000000000000002'
const SCRIPT = 'Restart-Service -Name Spooler -Force\nGet-Service -Name Spooler\n'
const SHA = sha256Hex(new TextEncoder().encode(SCRIPT))

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    client: null as unknown,
    capabilities: ref<string[]>(['view_machines', 'run_commands']),
    meStatus: ref('success'),
    org: ref<string | null>('org00000000000000000000000000001'),
    user: ref<{ id: string; email: string; twoFactorEnabled?: boolean } | null>({ id: 'user0000000000000000000000000001', email: 'claire@exemple.fr' }),
    /** Codes TOTP reçus par `twoFactor.verifyTotp`, et sa réponse. */
    totpCodes: [] as string[],
    totpResult: { data: { token: 't' }, error: null } as { data: unknown; error: { code?: string; status?: number } | null },
    orgs: [] as { id: string; name: string }[],
    /** Organisation active de la session côté serveur (lue avant que la coque ne la connaisse). */
    sessionOrg: 'org00000000000000000000000000001' as string | null,
    events: [] as string[],
    navigations: [] as { to: unknown; options: unknown }[],
    signOuts: 0,
  }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), canStop: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({
  user: h.user,
  activeOrganizationId: h.org,
  allowed: () => true,
  switchOrganization: async (id: string) => {
    h.events.push(`switch:${id}`)
    h.org.value = id
  },
}))
mockNuxtImport('navigateTo', () => (to: unknown, options?: unknown) => {
  h.navigations.push({ to, options })
  return Promise.resolve()
})
vi.mock('~/utils/auth-client', () => ({
  authClient: {
    getSession: async () => ({ data: { user: { id: 'user0000000000000000000000000001' }, session: { activeOrganizationId: h.sessionOrg } } }),
    signOut: async () => {
      h.signOuts++
      return { data: { success: true }, error: null }
    },
    organization: { list: async () => ({ data: h.orgs, error: null }) },
    twoFactor: {
      verifyTotp: async ({ code }: { code: string }) => {
        h.totpCodes.push(code)
        return h.totpResult
      },
    },
  },
}))

registerEndpoint('/api/console/members', () => [
  { userId: 'user0000000000000000000000000001', name: 'Claire Morel', email: 'claire@exemple.fr' },
  { userId: 'user0000000000000000000000000002', name: 'Paul Martin', email: 'paul@exemple.fr' },
])
registerEndpoint('/api/console/mcp-clients', () => [{ clientId: 'cli-1', name: 'Claude Code', host: '127.0.0.1:53682', createdAt: '2026-11-30T09:00:00Z' }])

function machine(i: number, status: 'online' | 'offline', available = true) {
  return { id: `0b6f2a52-6a0e-4c43-9a83-1f1a4d0c${String(i).padStart(4, '0')}`, hostname: `PC-COMPTA-${String(i).padStart(2, '0')}`, os_family: 'windows', status, available }
}

function action(extra: Record<string, unknown> = {}) {
  return {
    id: REQ,
    kind: 'execution',
    status: 'pending',
    requested_by: ME,
    client_id: 'cli-1',
    reason: 'Le spouleur d’impression est planté sur PC-COMPTA-01 : je le redémarre.',
    shell: 'powershell',
    context: 'system',
    timeout_secs: 120,
    script_id: null,
    script_body: SCRIPT,
    script_sha256: SHA,
    machines: [machine(1, 'online')],
    duration_minutes: null,
    created_at: new Date(Date.now() - 60_000).toISOString(),
    expires_at: new Date(Date.now() + 10 * 60_000).toISOString(),
    decided_by: null,
    decided_at: null,
    decision_note: null,
    execution_id: null,
    mine: true,
    ...extra,
  }
}

/** API simulée d'une demande : lecture, validation et refus. */
function api(initial: Record<string, unknown>, routes: Record<string, (opts: Record<string, unknown>) => ReturnType<typeof ok>> = {}) {
  let current = initial
  return createFakeClient({
    'GET /ai-actions/{id}': () => {
      h.events.push('GET')
      return ok(current)
    },
    'POST /ai-actions/{id}/approve': () => {
      current = { ...current, status: 'approved', decided_by: ME, decided_at: new Date().toISOString(), execution_id: EXEC }
      return ok(current)
    },
    'POST /ai-actions/{id}/refuse': (opts) => {
      current = { ...current, status: 'refused', decided_by: ME, decided_at: new Date().toISOString(), decision_note: (opts.body as { note: string | null }).note }
      return ok(current)
    },
    'GET /ai-actions': () => ok({ items: [], next_offset: null }),
    ...routes,
  })
}

const at = (org = ORG) => `/ai-actions/${REQ}?org=${org}`

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'run_commands']
  h.meStatus.value = 'success'
  h.org.value = ORG
  h.user.value = { id: ME, email: 'claire@exemple.fr' }
  h.orgs = [
    { id: ORG, name: 'Cabinet Morel' },
    { id: OTHER_ORG, name: 'Clinique du Parc' },
  ]
  h.sessionOrg = ORG
  h.events.length = 0
  h.navigations.length = 0
  h.signOuts = 0
  h.totpCodes.length = 0
  h.totpResult = { data: { token: 't' }, error: null }
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('écran de validation', () => {
  it('montre tout : script intégral numéroté et empreinte, contexte SYSTEM en évidence, justification étiquetée', async () => {
    h.client = api(action()).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="script-viewer"]').exists())

    const lines = w.findAll('[data-test="script-line"]')
    expect(lines).toHaveLength(2)
    expect(lines.map((l) => l.get('[data-test="script-line-number"]').text())).toEqual(['1', '2'])
    expect(lines.map((l) => l.get('[data-test="script-line-text"]').text())).toEqual(['Restart-Service -Name Spooler -Force', 'Get-Service -Name Spooler'])
    expect(w.get('[data-test="script-line-text"]').classes()).toContain('whitespace-pre-wrap')
    expect(w.get('[data-test="script-viewer"] table').classes()).toContain('font-mono')
    expect(w.get('[data-test="script-sha256"]').text()).toBe(SHA)
    expect(w.find('[data-test="script-sha256-ok"]').exists()).toBe(true)
    expect(w.get('[data-test="script-origin"]').text()).toContain('Script écrit par l’agent')

    const context = w.get('[data-test="context"]')
    expect(context.get('[data-test="context-value"]').text()).toBe('SYSTEM')
    expect(context.text()).toContain('tous les droits sur l’appareil')
    expect(context.classes()).toContain('border-(--err)')

    expect(w.get('[data-test="reason-label"]').text()).toBe('Justification écrite par l’agent')
    expect(w.get('[data-test="reason-text"]').text()).toBe('Le spouleur d’impression est planté sur PC-COMPTA-01 : je le redémarre.')
    expect(w.get('[data-test="reason"]').text()).toContain('il peut se tromper ou avoir été manipulé')

    await waitFor(() => w.get('[data-test="client"]').text().includes('Claude Code'))
    expect(w.get('[data-test="client"]').text()).toBe('Claude Code (agent IA)')
    await waitFor(() => w.get('[data-test="requester"]').text().includes('Claire Morel'))
    expect(w.get('[data-test="requester"]').text()).toBe('Claire Morel (vous)')
    expect(w.get('[data-test="shell"]').text()).toBe('PowerShell')
    expect(w.get('[data-test="timeout"]').text()).toBe('120 s')
    expect(w.get('[data-test="remaining"]').text()).toMatch(/^(9|10) min \d+ s$/)
    expect(w.get('[data-test="machine-row"]').text()).toContain('PC-COMPTA-01')
    expect(w.get('[data-test="machine-row"]').text()).toContain('Windows')
    expect(w.get('[data-test="machine-row"]').text()).toContain('En ligne')
    expect(w.get('[data-test="help-link"]').attributes('href')).toBe('/help/ai-actions')
  })

  it('empreinte annoncée différente du texte, caractères invisibles : signalés', async () => {
    h.client = api(action({ script_body: 'echo ok\u202E\n', script_sha256: 'ab'.repeat(32) })).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="script-viewer"]').exists())
    expect(w.find('[data-test="script-sha256-mismatch"]').exists()).toBe(true)
    expect(w.find('[data-test="script-sha256-ok"]').exists()).toBe(false)
    expect(w.find('[data-test="script-hidden-chars"]').exists()).toBe(true)
    expect(w.get('[data-test="script-line-text"]').text()).toBe('echo ok⟦U+202E⟧')
  })

  it('script de la bibliothèque : nom du script d’origine, texte figé affiché', async () => {
    const scriptId = 'c1c1c1c1-0000-4000-8000-000000000001'
    h.client = api(action({ script_id: scriptId }), {
      'GET /scripts/{id}': () => ok({ id: scriptId, name: 'Redémarrer le spouleur', body: 'autre texte', shell: 'powershell', description: '', created_at: '', created_by: ME, updated_at: '' }),
    }).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.get('[data-test="script-origin"]').text().includes('Redémarrer le spouleur'))
    expect(w.get('[data-test="script-origin"]').text()).toContain('Copie figée du script de la bibliothèque « Redémarrer le spouleur »')
    expect(w.text()).not.toContain('autre texte')
  })

  it('contexte utilisateur connecté : affiché comme tel', async () => {
    h.client = api(action({ context: 'logged_on_user' })).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="context"]').exists())
    expect(w.get('[data-test="context-value"]').text()).toBe('Utilisateur connecté')
    expect(w.get('[data-test="context"]').text()).toContain('session de l’utilisateur connecté')
  })

  it('aucun appareil en ligne : « Valider » désactivé, rien envoyé', async () => {
    const fake = api(action({ machines: [machine(1, 'offline'), machine(2, 'offline'), machine(3, 'online', false)] }))
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    expect(w.get('[data-test="approve"]').attributes('disabled')).toBeDefined()
    expect(w.get('[data-test="none-online"]').text()).toContain('Aucun appareil n’est en ligne')
    expect(w.find('[data-test="machine-removed"]').exists()).toBe(true)
    await w.get('[data-test="approve"]').trigger('click')
    await settle()
    expect(fake.callsTo('POST', '/ai-actions/{id}/approve')).toHaveLength(0)
  })

  it('certains appareils hors ligne : avertissement explicite, « Valider » possible', async () => {
    h.client = api(action({ machines: [machine(1, 'online'), machine(2, 'offline'), machine(3, 'offline')] })).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    expect(w.get('[data-test="offline-warning"]').text()).toContain('2 appareils hors ligne ne recevront pas l’ordre')
    expect(w.get('[data-test="approve"]').attributes('disabled')).toBeUndefined()
  })

  it('plus de 20 appareils : repliés au-delà, dépliables', async () => {
    h.client = api(action({ machines: Array.from({ length: 25 }, (_, i) => machine(i + 1, 'online')) })).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.findAll('[data-test="machine-row"]').length > 0)
    expect(w.findAll('[data-test="machine-row"]')).toHaveLength(20)
    expect(w.get('[data-test="machines-toggle"]').text()).toBe('Afficher les 5 autres appareils')
    await w.get('[data-test="machines-toggle"]').trigger('click')
    await waitFor(() => w.findAll('[data-test="machine-row"]').length === 25)
  })

  it('« Valider et exécuter » : validation envoyée, lien vers l’exécution', async () => {
    const fake = api(action())
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    expect(w.get('[data-test="approve"]').text()).toBe('Valider et exécuter')
    await w.get('[data-test="approve"]').trigger('click')
    await waitFor(() => w.find('[data-test="open-execution"]').exists())
    const calls = fake.callsTo('POST', '/ai-actions/{id}/approve')
    expect(calls).toHaveLength(1)
    expect(calls[0]?.options.params?.path).toEqual({ id: REQ })
    expect(calls[0]?.options.body).toBeUndefined()
    expect(w.get('[data-test="open-execution"]').attributes('href')).toBe(`/executions/${EXEC}`)
    expect(w.get('[data-test="status"]').text()).toBe('Validée')
    expect(w.find('[data-test="approve"]').exists()).toBe(false)
  })

  it('connexion trop ancienne (reauth_required), sans double authentification : « Se reconnecter pour valider » → déconnexion, connexion, retour ici', async () => {
    const fake = api(action(), { 'POST /ai-actions/{id}/approve': () => fail(403, 'reauth_required') })
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    await w.get('[data-test="approve"]').trigger('click')
    await waitFor(() => w.find('[data-test="reauth-button"]').exists())
    expect(w.get('[data-test="reauth"]').text()).toContain('votre connexion date de plus de 15 minutes')
    expect(w.get('[data-test="reauth-button"]').text()).toBe('Se reconnecter pour valider')
    await w.get('[data-test="reauth-button"]').trigger('click')
    await waitFor(() => h.navigations.length > 0)
    expect(h.signOuts).toBe(1)
    expect(h.navigations.at(-1)?.to).toEqual({ path: '/login', query: { redirect: at() } })
  })

  it('connexion trop ancienne, double authentification active : code TOTP dans une boîte, puis validation sans reconnexion', async () => {
    h.user.value = { id: ME, email: 'claire@exemple.fr', twoFactorEnabled: true }
    let approvals = 0
    const fake = api(action(), {
      'POST /ai-actions/{id}/approve': () => {
        approvals++
        return approvals === 1 ? fail(403, 'reauth_required') : ok(action({ status: 'approved', decided_by: ME, decided_at: new Date().toISOString(), execution_id: EXEC }))
      },
    })
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    await w.get('[data-test="approve"]').trigger('click')
    await waitFor(() => !!document.body.querySelector('[data-test="step-up-code"]'))
    expect(w.find('[data-test="reauth"]').exists()).toBe(false)
    const dialog = document.body.querySelector('[data-test="step-up-code"]')?.closest('[role="dialog"]') as HTMLElement
    expect(dialog.textContent).toContain('Confirmez votre identité')
    const confirm = [...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Confirmer et valider') as HTMLButtonElement

    // Code faux : message, la boîte reste ouverte, rien n'est revalidé.
    h.totpResult = { data: null, error: { code: 'INVALID_CODE', status: 401 } }
    const input = document.body.querySelector<HTMLInputElement>('[data-test="step-up-code"]') as HTMLInputElement
    input.value = '000000'
    input.dispatchEvent(new Event('input'))
    await settle()
    confirm.click()
    await waitFor(() => h.totpCodes.length === 1)
    await settle()
    expect(approvals).toBe(1)
    expect(document.body.querySelector('[data-test="step-up-code"]')).not.toBeNull()

    // Code juste : la validation repart d'elle-même.
    h.totpResult = { data: { token: 't' }, error: null }
    input.value = '123 456'
    input.dispatchEvent(new Event('input'))
    await settle()
    confirm.click()
    await waitFor(() => approvals === 2)
    expect(h.totpCodes.at(-1)).toBe('123456')
    await waitFor(() => w.find('[data-test="open-execution"]').exists())
    expect(h.signOuts).toBe(0)
    expect(h.navigations).toHaveLength(0)
  })

  it('« mode sudo » : session fermée après trop de codes faux → reconnexion', async () => {
    h.user.value = { id: ME, email: 'claire@exemple.fr', twoFactorEnabled: true }
    h.client = api(action(), { 'POST /ai-actions/{id}/approve': () => fail(403, 'reauth_required') }).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    await w.get('[data-test="approve"]').trigger('click')
    await waitFor(() => !!document.body.querySelector('[data-test="step-up-code"]'))
    h.totpResult = { data: null, error: { code: 'INVALID_TWO_FACTOR_COOKIE', status: 401 } }
    const input = document.body.querySelector<HTMLInputElement>('[data-test="step-up-code"]') as HTMLInputElement
    input.value = '000000'
    input.dispatchEvent(new Event('input'))
    await settle()
    const dialog = input.closest('[role="dialog"]') as HTMLElement
    ;([...dialog.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Confirmer et valider') as HTMLButtonElement).click()
    await waitFor(() => h.navigations.length > 0)
    expect(h.signOuts).toBe(1)
    expect(h.navigations.at(-1)?.to).toEqual({ path: '/login', query: { redirect: at() } })
  })

  it('demande tranchée entre-temps (machines_changed) : message, demande relue', async () => {
    let refused = false
    const fake = api(action(), {
      'GET /ai-actions/{id}': () => ok(refused ? action({ status: 'refused', decided_by: ME, decided_at: new Date().toISOString(), decision_note: 'machines_changed' }) : action()),
      'POST /ai-actions/{id}/approve': () => {
        refused = true
        return fail(409, 'machines_changed')
      },
    })
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    await w.get('[data-test="approve"]').trigger('click')
    await waitFor(() => w.find('[data-test="refused"]').exists())
    expect(w.text()).toContain('Des appareils ont quitté l’organisation depuis la proposition')
    expect(fake.callsTo('GET', '/ai-actions/{id}')).toHaveLength(2)
  })

  it('refus avec motif : le motif est envoyé et affiché', async () => {
    const fake = api(action())
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="refuse"]').exists())
    await w.get('[data-test="refuse"]').trigger('click')
    await waitFor(() => w.find('[data-test="refuse-note"]').exists())
    await w.get('[data-test="refuse-note"]').setValue('  Pas sur ce poste, voir avec l’utilisateur.  ')
    await w.get('[data-test="refuse-confirm"]').trigger('click')
    await waitFor(() => w.find('[data-test="refused-note"]').exists())
    const calls = fake.callsTo('POST', '/ai-actions/{id}/refuse')
    expect(calls).toHaveLength(1)
    expect(calls[0]?.options.body).toEqual({ note: 'Pas sur ce poste, voir avec l’utilisateur.' })
    expect(w.get('[data-test="refused-note"]').text()).toBe('Motif : Pas sur ce poste, voir avec l’utilisateur.')
    expect(fake.callsTo('POST', '/ai-actions/{id}/approve')).toHaveLength(0)
  })

  it('refus sans motif : note nulle', async () => {
    const fake = api(action())
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="refuse"]').exists())
    await w.get('[data-test="refuse"]').trigger('click')
    await waitFor(() => w.find('[data-test="refuse-confirm"]').exists())
    await w.get('[data-test="refuse-confirm"]').trigger('click')
    await waitFor(() => fake.callsTo('POST', '/ai-actions/{id}/refuse').length === 1)
    expect(fake.callsTo('POST', '/ai-actions/{id}/refuse')[0]?.options.body).toEqual({ note: null })
  })

  it('demande d’un autre membre : lecture seule expliquée, aucun bouton', async () => {
    h.client = api(action({ requested_by: COLLEAGUE, mine: false })).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="not-mine"]').exists())
    await waitFor(() => w.get('[data-test="not-mine"]').text().includes('Paul Martin'))
    expect(w.get('[data-test="not-mine"]').text()).toContain('Seule la personne pour qui l’agent agit (Paul Martin)')
    expect(w.find('[data-test="approve"]').exists()).toBe(false)
    expect(w.find('[data-test="refuse"]').exists()).toBe(false)
    // Tout le reste est lisible.
    expect(w.find('[data-test="script-viewer"]').exists()).toBe(true)
  })

  it('sans la capacité run_commands : pas de validation, explication', async () => {
    h.capabilities.value = ['view_machines']
    h.client = api(action()).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="not-allowed"]').exists())
    expect(w.find('[data-test="approve"]').exists()).toBe(false)
  })

  it('demande expirée : aucune décision possible', async () => {
    h.client = api(action({ status: 'expired' })).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="expired"]').exists())
    expect(w.get('[data-test="status"]').text()).toBe('Expirée')
    expect(w.find('[data-test="approve"]').exists()).toBe(false)
  })
})

describe('organisation du lien (?org=)', () => {
  it('autre organisation dont la personne est membre : bascule, puis affichage', async () => {
    const fake = api(action())
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at(OTHER_ORG) })
    await waitFor(() => w.find('[data-test="script-viewer"]').exists())
    expect(h.events).toEqual([`switch:${OTHER_ORG}`, 'GET'])
    expect(h.org.value).toBe(OTHER_ORG)
    expect(w.find('[data-test="not-found"]').exists()).toBe(false)
  })

  it('organisation active déjà la bonne : aucune bascule', async () => {
    h.client = api(action()).client
    const w = await mount(AiActionPage, { route: at(ORG) })
    await waitFor(() => w.find('[data-test="script-viewer"]').exists())
    expect(h.events).toEqual(['GET'])
  })

  it('lien ouvert dans un nouvel onglet (session pas encore lue), déjà la bonne organisation : aucune bascule', async () => {
    h.org.value = null
    h.sessionOrg = ORG
    h.client = api(action()).client
    const w = await mount(AiActionPage, { route: at(ORG) })
    await waitFor(() => w.find('[data-test="script-viewer"]').exists())
    expect(h.events).toEqual(['GET'])
  })

  it('lien ouvert dans un nouvel onglet, autre organisation : bascule', async () => {
    h.org.value = null
    h.sessionOrg = ORG
    h.client = api(action()).client
    const w = await mount(AiActionPage, { route: at(OTHER_ORG) })
    await waitFor(() => w.find('[data-test="script-viewer"]').exists())
    expect(h.events).toEqual([`switch:${OTHER_ORG}`, 'GET'])
  })

  it('organisation dont la personne n’est pas membre : « introuvable » expliqué, rien demandé', async () => {
    const fake = api(action())
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at(STRANGER_ORG) })
    await waitFor(() => w.find('[data-test="not-member"]').exists())
    expect(w.get('[data-test="not-member"]').text()).toContain('organisation dont vous n’êtes pas membre')
    expect(fake.callsTo('GET', '/ai-actions/{id}')).toHaveLength(0)
    expect(h.org.value).toBe(ORG)
  })

  it('demande inconnue de l’organisation active : « introuvable » expliqué', async () => {
    h.client = api(action(), { 'GET /ai-actions/{id}': () => fail(404, 'not_found') }).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="not-found"]').exists())
    expect(w.get('[data-test="not-found"]').text()).toContain('introuvable dans l’organisation active')
  })
})

describe('liste des demandes', () => {
  it('en attente puis historique ; chaque demande s’ouvre sur sa page ; aucune validation groupée', async () => {
    const pendingOne = action()
    const approved = action({ id: 'a1a1a1a1-0000-4000-8000-000000000002', status: 'approved', execution_id: EXEC })
    const refused = action({ id: 'a1a1a1a1-0000-4000-8000-000000000003', status: 'refused', requested_by: COLLEAGUE, mine: false })
    const fake = createFakeClient({
      'GET /ai-actions': (opts) => {
        const query = (opts.params as { query?: Record<string, unknown> } | undefined)?.query ?? {}
        return ok({ items: query.status === 'pending' ? [pendingOne] : [pendingOne, approved, refused], next_offset: null })
      },
    })
    h.client = fake.client
    const w = await mount(AiActionsPage, { route: '/ai-actions' })
    await waitFor(() => w.findAll('[data-test="ai-action-row"]').length === 3)
    const pendingRows = w.get('[data-test="section-pending"]').findAll('[data-test="ai-action-row"]')
    const historyRows = w.get('[data-test="section-history"]').findAll('[data-test="ai-action-row"]')
    expect(pendingRows).toHaveLength(1)
    expect(pendingRows[0]?.attributes('href')).toBe(`/ai-actions/${REQ}`)
    expect(pendingRows[0]?.get('[data-test="mine"]').text()).toBe('Pour vous')
    expect(historyRows.map((r) => r.get('[data-test="status"]').text())).toEqual(['Validée', 'Refusée'])
    expect(w.get('[data-test="one-by-one"]').text()).toContain('il n’y a pas de validation groupée')
    // Aucun bouton de décision sur la liste.
    expect(w.find('[data-test="approve"]').exists()).toBe(false)
    expect(w.findAll('button').filter((b) => /valider|approve/i.test(b.text()))).toHaveLength(0)
    expect(fake.callsTo('GET', '/ai-actions').map((c) => c.options.params?.query?.status ?? null)).toEqual(['pending', null])
  })

  it('sans la capacité run_commands : écran refusé', async () => {
    h.capabilities.value = ['view_machines']
    h.client = createFakeClient({ 'GET /ai-actions': () => fail(403, 'forbidden') }).client
    const w = await mount(AiActionsPage, { route: '/ai-actions' })
    expect(w.find('[data-test="forbidden"]').exists()).toBe(true)
  })
})

describe('compteur du menu', () => {
  const Counter = defineComponent({
    setup() {
      const { count } = watchPendingAiActions()
      return () => hyper('span', { 'data-test': 'count' }, String(count.value))
    },
  })

  it('demandes en attente de la personne dans l’organisation active ; relu au changement d’organisation', async () => {
    const fake = createFakeClient({
      'GET /ai-actions': () => ok({ items: h.org.value === ORG ? [action(), action({ id: 'x2' })] : [], next_offset: null }),
    })
    h.client = fake.client
    const w = await mount(Counter)
    await waitFor(() => w.get('[data-test="count"]').text() === '2')
    expect(fake.callsTo('GET', '/ai-actions')[0]?.options.params?.query).toEqual({ mine: true, status: 'pending', limit: 50 })
    h.org.value = OTHER_ORG
    await nextTick()
    await waitFor(() => w.get('[data-test="count"]').text() === '0')
    expect(fake.callsTo('GET', '/ai-actions').length).toBeGreaterThanOrEqual(2)
  })

  it('sans la capacité run_commands : rien demandé, aucun compteur', async () => {
    h.capabilities.value = ['view_machines']
    const fake = createFakeClient({ 'GET /ai-actions': () => ok({ items: [action()], next_offset: null }) })
    h.client = fake.client
    const w = await mount(Counter)
    await settle()
    expect(w.get('[data-test="count"]').text()).toBe('0')
    expect(fake.callsTo('GET', '/ai-actions')).toHaveLength(0)
  })
})

describe('session de dépannage visuel (spec §10)', () => {
  const desktop = (extra: Record<string, unknown> = {}) =>
    action({ kind: 'desktop_session', shell: null, context: null, timeout_secs: null, script_body: null, script_sha256: null, duration_minutes: 15, ...extra })

  it('en attente : ce que l’agent pourra faire, consentement du poste, « Valider et ouvrir la session »', async () => {
    h.capabilities.value = ['view_machines', 'run_commands', 'remote_control']
    h.client = api(desktop()).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    expect(w.get('[data-test="desktop-scope"]').text()).toContain('L’agent IA verra l’écran de PC-COMPTA-01')
    expect(w.get('[data-test="desktop-scope"]').text()).toContain('15 min')
    expect(w.get('[data-test="desktop-consent"]').text()).toContain('Agent IA')
    expect(w.get('[data-test="approve"]').text()).toBe('Valider et ouvrir la session')
    expect(w.find('[data-test="context"]').exists()).toBe(false)
  })

  it('bureau ouvert entre-temps (desktop_in_use) : message, demande relue', async () => {
    h.capabilities.value = ['view_machines', 'run_commands', 'remote_control']
    let refused = false
    const fake = api(desktop(), {
      'GET /ai-actions/{id}': () => ok(refused ? desktop({ status: 'refused', decided_by: ME, decided_at: new Date().toISOString(), decision_note: 'une session de bureau est déjà ouverte' }) : desktop()),
      'POST /ai-actions/{id}/approve': () => {
        refused = true
        return fail(409, 'desktop_in_use')
      },
    })
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="approve"]').exists())
    await w.get('[data-test="approve"]').trigger('click')
    await waitFor(() => w.find('[data-test="refused"]').exists())
    expect(w.text()).toContain('Une session de bureau vient de s’ouvrir sur cet appareil')
    expect(w.find('[data-test="approve"]').exists()).toBe(false)
    expect(fake.callsTo('GET', '/ai-actions/{id}')).toHaveLength(2)
  })

  it('sans la prise en main à distance : pas de validation, explication', async () => {
    h.capabilities.value = ['view_machines', 'run_commands']
    h.client = api(desktop()).client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="not-allowed"]').exists())
    expect(w.get('[data-test="not-allowed"]').text()).toContain('prise en main à distance')
    expect(w.find('[data-test="approve"]').exists()).toBe(false)
  })

  it('session ouverte : « Arrêter la session de l’agent » l’arrête', async () => {
    const ends = new Date(Date.now() + 10 * 60_000).toISOString()
    const open = desktop({ status: 'approved', decided_by: ME, decided_at: new Date().toISOString(), session_open: true, session_id: EXEC, session_ends_at: ends })
    const fake = api(open, {
      'POST /ai-actions/{id}/stop': () => ok({ ...open, session_open: false, session_id: null, session_ends_at: null, session_closed_at: new Date().toISOString() }),
    })
    h.client = fake.client
    const w = await mount(AiActionPage, { route: at() })
    await waitFor(() => w.find('[data-test="stop-session"]').exists())
    expect(w.get('[data-test="session-live"]').text()).toContain('Session de l’agent en cours')
    expect(w.get('[data-test="stop-session"]').text()).toContain('Arrêter la session de l’agent')
    await w.get('[data-test="stop-session"]').trigger('click')
    await waitFor(() => w.find('[data-test="session-closed"]').exists())
    const calls = fake.callsTo('POST', '/ai-actions/{id}/stop')
    expect(calls).toHaveLength(1)
    expect(calls[0]?.options.params?.path).toEqual({ id: REQ })
    expect(w.find('[data-test="stop-session"]').exists()).toBe(false)
  })

  it('liste : une session ouverte s’arrête depuis la liste', async () => {
    const open = desktop({ status: 'approved', session_open: true })
    const fake = createFakeClient({
      'GET /ai-actions': (opts) => {
        const query = (opts.params as { query?: { status?: string } } | undefined)?.query
        return ok({ items: query?.status === 'pending' ? [] : [open], next_offset: null })
      },
      'POST /ai-actions/{id}/stop': () => ok({ ...open, session_open: false }),
    })
    h.client = fake.client
    const w = await mount(AiActionsPage, { route: '/ai-actions' })
    await waitFor(() => w.find('[data-test="stop-session"]').exists())
    await w.get('[data-test="stop-session"]').trigger('click')
    await waitFor(() => fake.callsTo('POST', '/ai-actions/{id}/stop').length === 1)
    await waitFor(() => !w.find('[data-test="stop-session"]').exists())
  })
})

describe('origine d’une exécution', () => {
  it('« Proposée par <application> (agent IA), validée par <personne> », lien vers la demande', async () => {
    h.client = api(action({ status: 'approved', decided_by: ME, execution_id: EXEC })).client
    const w = await mount(ExecutionAiOrigin, { props: { requestId: REQ, author: ME } })
    await waitFor(() => w.get('[data-test="ai-origin-text"]').text().includes('Claude Code'))
    await waitFor(() => w.get('[data-test="ai-origin-text"]').text().includes('Claire Morel'))
    expect(w.get('[data-test="ai-origin-text"]').text()).toBe('Proposée par Claude Code (agent IA), validée par Claire Morel')
    expect(w.get('[data-test="ai-origin-link"]').attributes('href')).toBe(`/ai-actions/${REQ}`)
  })
})
