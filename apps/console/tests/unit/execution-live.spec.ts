// @vitest-environment happy-dom
// Suivi en direct d'une exécution (lot 2) : sortie, code de retour, durée et état par machine,
// machine hors ligne signalée comme telle, annulation (critère 3).
import { afterEach, describe, expect, it } from 'vitest'

import ExecutionLive from '../../app/components/ExecutionLive.vue'
import { fakeApi, json, me, route, sseStream } from './support/fake-api'
import { missingKeys, mountWith, settle } from './support/mount'

const EXEC = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd'
const M1 = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const M2 = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb'
const names: Record<string, string> = { [M1]: 'PC-COMPTA-01', [M2]: 'PC-ATELIER-07' }
const res = (machine_id: string, status: string, extra: Record<string, unknown> = {}) => ({ machine_id, status, stdout: '', stderr: '', output_truncated: false, ...extra })

function setup(capabilities = ['view_machines', 'run_commands'], roleCapabilities = capabilities) {
  const s = sseStream()
  const finalResults = { items: [res(M1, 'completed', { exit_code: 0, duration_ms: 1500, stdout: 'Handles  NPM(K)\n' }), res(M2, 'offline')], next_offset: null }
  const fake = fakeApi([
    me(capabilities, roleCapabilities),
    route('GET', /^\/machines\/[0-9a-f-]+$/, (_r, url) => {
      const id = url.pathname.split('/').pop() as string
      return json({ id, agent_id: 'x', group_id: M1, hostname: names[id], agent_version: '0.1.0', status: id === M1 ? 'online' : 'offline', enrolled_at: '2026-11-01T10:00:00Z' })
    }),
    route('GET', `/executions/${EXEC}/events`, () => s.response()),
    route('GET', `/executions/${EXEC}/results`, () => json(finalResults)),
    route('POST', `/executions/${EXEC}/cancel`, () => json({ notified: [M1] }, 202)),
  ])
  return { s, fake }
}

const row = (w: ReturnType<typeof mountWith>, id: string) => w.find(`[data-run="${id}"]`)

afterEach(() => {
  expect(missingKeys).toEqual([])
  document.body.innerHTML = ''
})

describe('ExecutionLive', () => {
  it('affiche en direct la sortie, puis le code de retour et la durée ; la machine hors ligne est signalée', async () => {
    const { s, fake } = setup()
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    s.send('snapshot', { type: 'snapshot', results: [res(M1, 'running'), res(M2, 'offline')] })
    await settle()
    expect(row(w, M1).text()).toContain('PC-COMPTA-01')
    expect(row(w, M1).find('[data-status]').attributes('data-status')).toBe('running')
    expect(row(w, M2).find('[data-status]').attributes('data-status')).toBe('offline')
    expect(row(w, M2).text()).toContain('Hors ligne au lancement : non exécuté, rien en file d')
    expect(row(w, M2).text()).not.toContain('En attente')
    expect(w.find('[data-test=offline-notice]').exists()).toBe(true)

    s.send('output', { type: 'output', machine_id: M1, seq: 0, stream: 'stdout', data: 'Handles  NPM(K)\n' })
    s.send('output', { type: 'output', machine_id: M1, seq: 1, stream: 'stderr', data: 'avertissement\n' })
    await settle()
    const output = row(w, M1).find('[data-test=output]')
    expect(output.text()).toContain('Handles  NPM(K)')
    expect(output.find('[data-stream=stderr]').text()).toBe('avertissement')
    expect(w.find('[data-test=headline]').text()).toContain('Exécution en cours')

    s.send('finished', { type: 'finished', machine_id: M1, status: 'completed', exit_code: 0, duration_ms: 1500, output_truncated: false })
    s.send('end', { type: 'end' })
    await settle()
    expect(row(w, M1).find('[data-status]').attributes('data-status')).toBe('completed')
    expect(row(w, M1).find('[data-test=exit-code]').text()).toBe('code 0')
    expect(row(w, M1).find('[data-test=duration]').text()).toBe('1,5 s')
    // Une machine non exécutée : pas de coche verte, l'en-tête le dit (recette du 9/12, écart E).
    expect(w.find('[data-test=headline]').text()).toBe('Exécution incomplète · 1 / 2 appareils non exécutés')
    expect(w.get('[data-test=header-icon]').attributes('data-phase')).toBe('notRun')
    expect(fake.calls('GET', `/executions/${EXEC}/results`)).toHaveLength(1)
    expect(w.emitted('settled')).toHaveLength(1)
    expect(w.find('[data-test=cancel]').exists()).toBe(false)
  })

  it('interrompt l’exécution : la demande part au serveur, l’état arrive par le flux', async () => {
    const { s, fake } = setup()
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    s.send('snapshot', { type: 'snapshot', results: [res(M1, 'running')] })
    await settle()
    await w.find('[data-test=cancel]').trigger('click')
    await settle()
    expect(fake.calls('POST', `/executions/${EXEC}/cancel`)).toHaveLength(1)
    expect(w.find('[data-test=cancel-notice]').text()).toContain('1 appareil')

    s.send('finished', { type: 'finished', machine_id: M1, status: 'cancelled', duration_ms: 30000, output_truncated: false })
    await settle()
    expect(row(w, M1).find('[data-status]').attributes('data-status')).toBe('cancelled')
    expect(w.find('[data-test=cancel]').exists()).toBe(false)
  })

  it('fonctionnalité « Scripts » coupée : « Annuler » reste, le serveur l’accepte au rôle seul (#311)', async () => {
    const { s, fake } = setup(['view_machines'], ['view_machines', 'run_commands'])
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    s.send('snapshot', { type: 'snapshot', results: [res(M1, 'running')] })
    await settle()
    await w.find('[data-test=cancel]').trigger('click')
    await settle()
    expect(fake.calls('POST', `/executions/${EXEC}/cancel`)).toHaveLength(1)
  })

  it('sans la capacité d’exécution, pas de bouton d’annulation', async () => {
    const { s, fake } = setup(['view_machines'])
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    s.send('snapshot', { type: 'snapshot', results: [res(M1, 'running')] })
    await settle()
    expect(w.find('[data-test=cancel]').exists()).toBe(false)
  })

  it('une machine retirée du parc reste dans l’historique sous son nom, marquée « Supprimé », sans lecture de son détail', async () => {
    const { s, fake } = setup()
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    s.send('snapshot', {
      type: 'snapshot',
      results: [
        res(M1, 'completed', { exit_code: 0, duration_ms: 800, hostname: 'PC-COMPTA-01', machine_deleted: false }),
        res(M2, 'cancelled', { hostname: 'PC-RETIRE-09', machine_deleted: true, failure_reason: 'machine retirée du parc' }),
      ],
    })
    await settle()
    expect(row(w, M2).find('[data-test=machine-name]').text()).toBe('PC-RETIRE-09')
    expect(row(w, M2).find('[data-test=machine-deleted]').text()).toBe('Supprimé')
    expect(row(w, M2).text()).toContain('appareil retiré du parc')
    expect(row(w, M1).find('[data-test=machine-name]').text()).toBe('PC-COMPTA-01')
    expect(row(w, M1).find('[data-test=machine-deleted]').exists()).toBe(false)
    // Le nom vient du résultat : aucune lecture de `GET /machines/{id}` (404 pour une machine retirée).
    expect(fake.calls('GET', /^\/machines\//)).toHaveLength(0)
  })

  it('un code de sortie différent de 0 est en rouge d’erreur, au bureau comme au téléphone ; 0 reste neutre (#125, règle F)', async () => {
    const { s, fake } = setup()
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    s.send('snapshot', {
      type: 'snapshot',
      results: [
        res(M1, 'completed', { exit_code: 0, duration_ms: 800, hostname: 'PC-COMPTA-01', machine_deleted: false }),
        res(M2, 'failed', { exit_code: 2, duration_ms: 900, hostname: 'PC-ATELIER-07', machine_deleted: false }),
      ],
    })
    await settle()
    expect(row(w, M2).find('[data-test=exit-code]').text()).toBe('code 2')
    expect(row(w, M2).find('[data-test=exit-code]').classes()).toEqual(expect.arrayContaining(['text-(--err)!', 'max-sm:col-start-2']))
    expect(row(w, M1).find('[data-test=exit-code]').classes()).not.toContain('text-(--err)!')
    expect(row(w, M1).find('[data-test=exit-code]').classes().join(' ')).not.toMatch(/--ok/)
    // La pastille d'état reste, seule la couleur du texte du code change.
    expect(row(w, M2).find('.rmm-pill').exists()).toBe(true)
  })

  it('une machine en file (passage planifié pas encore envoyé) compte en cours, jamais en échec, et rien n’est en rouge (#125)', async () => {
    const s = sseStream()
    const results = [res(M1, 'completed', { exit_code: 0, duration_ms: 900 }), res(M2, 'queued', { waiting_reason: 'offline' })]
    const fake = fakeApi([
      me(['view_machines', 'run_commands']),
      route('GET', /^\/machines\/[0-9a-f-]+$/, (_r, url) => {
        const id = url.pathname.split('/').pop() as string
        return json({ id, agent_id: 'x', group_id: M1, hostname: names[id], agent_version: '0.1.0', status: id === M1 ? 'online' : 'offline', enrolled_at: '2026-11-01T10:00:00Z' })
      }),
      route('GET', `/executions/${EXEC}/events`, () => s.response()),
      route('GET', `/executions/${EXEC}/results`, () => json({ items: results, next_offset: null })),
    ])
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    s.send('snapshot', { type: 'snapshot', results })
    s.send('end', { type: 'end' })
    await settle()
    expect(row(w, M2).find('[data-status]').attributes('data-status')).toBe('queued')
    expect(w.find('[data-test=summary]').text()).toBe('Réussites : 1 · En attente : 1')
    // Seule reste une machine en attente de son retour : « En attente de rattrapage », horloge fixe en
    // avertissement, plus d'indicateur « en cours » (arbitrage de la designeuse).
    expect(w.find('[data-test=headline]').text()).toBe('En attente de rattrapage : 1 machine hors ligne')
    const icon = w.get('[data-test=header-icon]')
    expect(icon.attributes('data-phase')).toBe('waiting')
    expect(icon.classes()).toContain('text-(--warn)')
    expect(icon.html()).not.toContain('animate-spin')
    expect(row(w, M2).html()).not.toContain('--err')
  })

  it('tout annulé : « Exécution annulée », en gris ; les annulées ne comptent pas en échec (#125)', async () => {
    const s = sseStream()
    const results = [res(M1, 'cancelled'), res(M2, 'cancelled')]
    const fake = fakeApi([
      me(['view_machines', 'run_commands']),
      route('GET', /^\/machines\/[0-9a-f-]+$/, (_r, url) => {
        const id = url.pathname.split('/').pop() as string
        return json({ id, agent_id: 'x', group_id: M1, hostname: names[id], agent_version: '0.1.0', status: 'online', enrolled_at: '2026-11-01T10:00:00Z' })
      }),
      route('GET', `/executions/${EXEC}/events`, () => s.response()),
      route('GET', `/executions/${EXEC}/results`, () => json({ items: results, next_offset: null })),
    ])
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    s.send('snapshot', { type: 'snapshot', results })
    s.send('end', { type: 'end' })
    await settle()
    expect(w.find('[data-test=headline]').text()).toBe('Exécution annulée')
    expect(w.get('[data-test=header-icon]').attributes('data-phase')).toBe('cancelled')
    expect(w.find('[data-test=summary]').text()).toBe('Annulés : 2')
    expect(w.html()).not.toContain('--err')
  })

  it('une exécution introuvable affiche un message clair', async () => {
    const fake = fakeApi([me(['view_machines']), route('GET', `/executions/${EXEC}/events`, () => json({ code: 'not_found', message: '' }, 404))])
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    await settle()
    expect(w.find('[data-test=stream-error]').text()).toContain('Cette exécution est introuvable.')
  })

  it('suivi interrompu : bandeau dans le flux, sous la sortie déjà reçue, avec « Reprendre » (#125)', async () => {
    const { s, fake } = setup()
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC, retryDelaysMs: [] })
    await settle()
    s.send('snapshot', { type: 'snapshot', results: [res(M1, 'running')] })
    s.send('output', { type: 'output', machine_id: M1, seq: 0, stream: 'stdout', data: 'déjà reçu\n' })
    await settle()
    s.close()
    await settle()
    const banner = w.get('[data-test=stream-error]')
    expect(banner.attributes('role')).toBe('alert')
    expect(banner.find('[data-test=error-icon]').exists()).toBe(true)
    expect(banner.get('[data-test=error-title]').text()).toBe('Le suivi en direct a été interrompu.')
    // Même modèle que les états d'erreur : action sous le texte, « Reprendre » le suivi.
    expect(banner.element.lastElementChild?.getAttribute('data-test')).toBe('error-retry')
    expect(banner.get('[data-test=error-retry]').text()).toBe('Reprendre')
    // La sortie reçue reste affichée, au-dessus du bandeau.
    expect(row(w, M1).find('[data-test=output]').text()).toContain('déjà reçu')
    const card = w.find('.rmm-card').element
    expect(card.compareDocumentPosition(banner.element) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })
})

describe('ExecutionLive : en-tête selon le bilan et motifs du serveur (recette du 9/12)', () => {
  function mountResults(results: Record<string, unknown>[]) {
    const s = sseStream()
    const fake = fakeApi([
      me(['view_machines', 'run_commands']),
      route('GET', /^\/machines\/[0-9a-f-]+$/, (_r, url) => {
        const id = url.pathname.split('/').pop() as string
        return json({ id, agent_id: 'x', group_id: M1, hostname: names[id], agent_version: '0.1.0', status: 'online', enrolled_at: '2026-11-01T10:00:00Z' })
      }),
      route('GET', `/executions/${EXEC}/events`, () => s.response()),
      route('GET', `/executions/${EXEC}/results`, () => json({ items: results, next_offset: null })),
    ])
    const w = mountWith(ExecutionLive, fake, { executionId: EXEC })
    return {
      w,
      async finish() {
        await settle()
        s.send('snapshot', { type: 'snapshot', results })
        s.send('end', { type: 'end' })
        await settle()
      },
    }
  }

  it('écart E : un échec met l’en-tête en rouge, jamais de coche verte', async () => {
    const { w, finish } = mountResults([res(M1, 'timed_out', { duration_ms: 300000 }), res(M2, 'cancelled')])
    await finish()
    expect(w.get('[data-test=headline]').text()).toBe('Exécution terminée avec des échecs · 1 / 2 appareils en échec')
    const icon = w.get('[data-test=header-icon]')
    expect(icon.attributes('data-phase')).toBe('failed')
    expect(icon.classes()).toContain('text-(--err)')
    expect(icon.classes()).not.toContain('text-(--ok)')
  })

  it('écart E : la coche verte seulement quand tout a réussi', async () => {
    const { w, finish } = mountResults([res(M1, 'completed', { exit_code: 0 }), res(M2, 'completed', { exit_code: 0 })])
    await finish()
    expect(w.get('[data-test=headline]').text()).toBe('Exécution réussie · 2 / 2 appareils')
    expect(w.get('[data-test=header-icon]').classes()).toContain('text-(--ok)')
  })

  it('écart E : réussies et annulées, ni vert ni rouge', async () => {
    const { w, finish } = mountResults([res(M1, 'completed', { exit_code: 0 }), res(M2, 'cancelled')])
    await finish()
    expect(w.get('[data-test=headline]').text()).toBe('Exécution terminée · 1 / 2 appareils réussis')
    expect(w.get('[data-test=header-icon]').attributes('data-phase')).toBe('partial')
  })

  it('écart G : l’en-tête d’attente donne le motif réel du serveur, sans sous-titre redondant ni sortie vide', async () => {
    const { w, finish } = mountResults([res(M1, 'queued', { waiting_reason: 'maintenance_window' }), res(M2, 'queued', { waiting_reason: 'offline' })])
    await finish()
    expect(w.get('[data-test=headline]').text()).toBe('En attente de rattrapage : 1 machine hors ligne, 1 machine hors de sa fenêtre de maintenance')
    expect(w.find('[data-test=summary]').exists()).toBe(false)
    expect(row(w, M1).find('[data-status]').text()).toBe('En attente : fenêtre fermée')
    expect(row(w, M2).find('[data-status]').text()).toBe('En attente : hors ligne')
    // Repliées : rien à lire ; dépliées, une phrase au lieu d'une console « Aucune sortie. ».
    expect(row(w, M1).find('[data-test=output]').exists()).toBe(false)
    await row(w, M1).get('button').trigger('click')
    expect(row(w, M1).find('[data-test=output]').exists()).toBe(false)
    expect(row(w, M1).get('[data-test=no-output-yet]').text()).toContain('pas encore envoyé')
  })

  it('écart G : plusieurs machines au même motif, au pluriel', async () => {
    const { w, finish } = mountResults([res(M1, 'queued', { waiting_reason: 'offline' }), res(M2, 'queued', { waiting_reason: 'offline' })])
    await finish()
    expect(w.get('[data-test=headline]').text()).toBe('En attente de rattrapage : 2 machines hors ligne')
  })

  it('une machine non exécutée d’une tâche planifiée dit le motif du serveur, sans le bandeau « rien en file »', async () => {
    const { w, finish } = mountResults([
      res(M1, 'completed', { exit_code: 0 }),
      res(M2, 'offline', { failure_reason: "machine hors ligne pendant tout le délai de rattrapage : rien n'a été envoyé" }),
    ])
    await finish()
    expect(row(w, M2).get('[data-test=offline-reason]').text()).toBe('appareil hors ligne pendant tout le délai de rattrapage : rien n’a été envoyé')
    expect(w.find('[data-test=offline-notice]').exists()).toBe(false)
  })
})
