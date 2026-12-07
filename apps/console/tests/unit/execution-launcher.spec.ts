// @vitest-environment happy-dom
// Lancement d'un script (lot 2) : contexte obligatoire et affiché (critère 4), machines hors ligne
// signalées et rien en file (critère 5), script en clair ou de la bibliothèque.
import { afterEach, describe, expect, it } from 'vitest'

import ExecutionLauncher from '../../app/components/ExecutionLauncher.vue'
import ExecutionPanel from '../../app/components/ExecutionPanel.vue'
import { fakeApi, json, me, route } from './support/fake-api'
import { missingKeys, mountWith, settle } from './support/mount'

const ON = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const OFF = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb'
const SCRIPT = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc'
const EXEC = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd'

const machine = (id: string, hostname: string, status: 'online' | 'offline') => ({
  id,
  agent_id: 'ab'.repeat(32),
  group_id: 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee',
  hostname,
  agent_version: '0.1.0',
  status,
  enrolled_at: '2026-11-01T10:00:00Z',
  os_family: 'windows',
  os_name: 'Windows 11 Pro',
})
const MACHINES = { [ON]: machine(ON, 'PC-COMPTA-01', 'online'), [OFF]: machine(OFF, 'PC-ATELIER-07', 'offline') }
const WIFI = 'ffffffff-ffff-4fff-8fff-ffffffffffff'
const wifi = {
  id: WIFI,
  name: 'Wi-Fi',
  description: 'Connexion au réseau',
  shell: 'powershell',
  body: 'netsh wlan connect name=$env:RESEAU',
  parameters: [
    { name: 'RESEAU', description: 'Nom du réseau', default: 'Bureau', secret: false },
    { name: 'WIFI_KEY', description: 'Clé', secret: true },
  ],
  created_by: 'u1',
  created_at: '2026-11-01T10:00:00Z',
  updated_at: '2026-11-02T10:00:00Z',
}
const script = { id: SCRIPT, name: 'Espace disque', description: 'Espace libre par volume', shell: 'powershell', body: 'Get-PSDrive', parameters: [], created_by: 'u1', created_at: '2026-11-01T10:00:00Z', updated_at: '2026-11-02T10:00:00Z' }

function api(capabilities = ['view_machines', 'run_commands']) {
  const posted: unknown[] = []
  const fake = fakeApi([
    me(capabilities),
    route('GET', '/machines', () => json({ items: Object.values(MACHINES), total: 2, next_offset: null })),
    route('GET', /^\/machines\/[0-9a-f-]+$/, (_r, url) => {
      const m = MACHINES[url.pathname.split('/').pop() as string]
      return m ? json(m) : json({ code: 'not_found', message: '' }, 404)
    }),
    route('GET', '/scripts', () => json({ items: [script, wifi], next_offset: null })),
    route('POST', '/executions', async (request) => {
      const body = (await request.json()) as { machine_ids: string[] }
      posted.push(body)
      const execution = { id: EXEC, author: 'u1', shell: 'powershell', context: 'system', script: 'x', timeout_secs: 300, max_output_bytes: 1048576, created_at: '2026-11-27T10:00:00Z' }
      return json({ execution, dispatched: body.machine_ids.filter((id) => id === ON), offline: body.machine_ids.filter((id) => id === OFF) }, 201)
    }),
  ])
  return { ...fake, posted }
}

afterEach(() => {
  expect(missingKeys).toEqual([])
  document.body.innerHTML = ''
})

describe('ExecutionLauncher', () => {
  it('demande les paramètres du script, masque le secret et l’oublie après l’envoi', async () => {
    const fake = api()
    const w = mountWith(ExecutionLauncher, fake, { initialMachineIds: [ON], initialScriptId: WIFI })
    await settle()
    await w.find('[data-context=system]').trigger('click')
    const inputs = w.findAll('[data-test=parameter-value]')
    expect(inputs).toHaveLength(2)
    expect(inputs[0]!.attributes('type')).toBe('text')
    expect((inputs[0]!.element as HTMLInputElement).value).toBe('Bureau')
    expect(inputs[1]!.attributes('type')).toBe('password')
    // Secret obligatoire : pas d'envoi sans lui.
    expect(w.find('[data-test=run]').attributes('disabled')).toBeDefined()
    await inputs[1]!.setValue('s3cr3t')
    expect(w.find('[data-test=run]').attributes('disabled')).toBeUndefined()
    await w.find('form').trigger('submit')
    await settle()
    expect(fake.posted).toEqual([
      {
        machine_ids: [ON],
        context: 'system',
        timeout_secs: 300,
        script_id: WIFI,
        parameters: [
          { name: 'RESEAU', value: 'Bureau', secret: false },
          { name: 'WIFI_KEY', value: 's3cr3t', secret: true },
        ],
      },
    ])
    expect((w.findAll('[data-test=parameter-value]')[1]!.element as HTMLInputElement).value).toBe('')
  })

  it('refuse un paramètre au nom réservé dans un script en clair', async () => {
    const fake = api()
    const w = mountWith(ExecutionLauncher, fake, { initialMachineIds: [ON] })
    await settle()
    await w.find('[data-context=system]').trigger('click')
    await w.find('[data-test=script-body]').setValue('echo $JETON')
    await w.find('[data-test=add-inline-parameter]').trigger('click')
    await w.find('[data-test=inline-parameter-name]').setValue('LD_PRELOAD')
    expect(w.find('[data-test=run]').attributes('disabled')).toBeDefined()
    await w.find('[data-test=inline-parameter-name]').setValue('JETON')
    await w.find('[data-test=inline-parameter-value]').setValue('abc')
    await w.find('[data-test=inline-parameter-secret]').setValue(true)
    expect(w.find('[data-test=inline-parameter-value]').attributes('type')).toBe('password')
    await w.find('form').trigger('submit')
    await settle()
    expect(fake.posted).toEqual([
      { machine_ids: [ON], context: 'system', timeout_secs: 300, parameters: [{ name: 'JETON', value: 'abc', secret: true }], shell: 'powershell', script: 'echo $JETON' },
    ])
  })

  it('exige un contexte d’exécution explicite, puis l’affiche en clair', async () => {
    const fake = api()
    const w = mountWith(ExecutionLauncher, fake, { initialMachineIds: [ON] })
    await settle()
    await w.find('[data-test=script-body]').setValue('Get-Process')
    const run = w.find('[data-test=run]')
    expect(run.attributes('disabled')).toBeDefined()
    expect(w.find('[data-test=context-notice]').text()).toContain('aucun contexte n’est appliqué par défaut'.replace('’', "'"))

    await w.find('[data-context=system]').trigger('click')
    expect(run.attributes('disabled')).toBeUndefined()
    expect(w.find('[data-test=context-notice]').text()).toBe('Le script sera exécuté en tant que SYSTEM.')

    await w.find('[data-context=logged_on_user]').trigger('click')
    expect(w.find('[data-test=context-notice]').text()).toBe('Le script sera exécuté en tant que Utilisateur connecté.')
    await w.find('form').trigger('submit')
    await settle()
    expect(fake.posted).toEqual([{ machine_ids: [ON], context: 'logged_on_user', timeout_secs: 300, shell: 'powershell', script: 'Get-Process' }])
  })

  it('signale les machines hors ligne avant l’envoi ; le serveur les rend hors ligne, rien en file', async () => {
    const fake = api()
    const w = mountWith(ExecutionLauncher, fake, { initialMachineIds: [ON, OFF] })
    await settle()
    const warning = w.find('[data-test=offline-warning]')
    expect(warning.exists()).toBe(true)
    expect(warning.text()).toContain('PC-ATELIER-07')
    expect(warning.text()).not.toContain('PC-COMPTA-01')
    expect(warning.text()).toContain('rien ne sera mis en file d')

    await w.find('[data-shell=bash]').trigger('click')
    await w.find('[data-test=script-body]').setValue('df -h')
    await w.find('[data-context=system]').trigger('click')
    expect(w.find('[data-test=run]').text()).toContain('Exécuter sur 2 appareils')
    await w.find('form').trigger('submit')
    await settle()
    const started = w.emitted('started')?.[0]?.[0] as { dispatched: string[]; offline: string[] }
    expect(started.dispatched).toEqual([ON])
    expect(started.offline).toEqual([OFF])
    expect(fake.posted[0]).toMatchObject({ shell: 'bash', context: 'system' })
  })

  it('un script de la bibliothèque est envoyé par son identifiant ; « Modifier une copie » repasse en clair', async () => {
    const fake = api()
    const w = mountWith(ExecutionLauncher, fake, { initialMachineIds: [ON], initialScriptId: SCRIPT })
    await settle()
    expect(w.find('[data-source=library]').attributes('aria-checked')).toBe('true')
    await w.find('[data-context=system]').trigger('click')
    await w.find('form').trigger('submit')
    await settle()
    expect(fake.posted[0]).toEqual({ machine_ids: [ON], context: 'system', timeout_secs: 300, script_id: SCRIPT })

    await w.find('[data-test=edit-copy]').trigger('click')
    expect((w.find('[data-test=script-body]').element as HTMLTextAreaElement).value).toBe('Get-PSDrive')
    await w.find('[data-test=script-body]').setValue('Get-PSDrive C')
    await w.find('form').trigger('submit')
    await settle()
    expect(fake.posted[1]).toEqual({ machine_ids: [ON], context: 'system', timeout_secs: 300, shell: 'powershell', script: 'Get-PSDrive C' })
  })

  it('refuse un délai hors bornes', async () => {
    const w = mountWith(ExecutionLauncher, api(), { initialMachineIds: [ON] })
    await settle()
    await w.find('[data-test=script-body]').setValue('hostname')
    await w.find('[data-context=system]').trigger('click')
    await w.find('[data-test=timeout]').setValue('0')
    expect(w.find('[data-test=run]').attributes('disabled')).toBeDefined()
    await w.find('[data-test=timeout]').setValue('600')
    expect(w.find('[data-test=run]').attributes('disabled')).toBeUndefined()
  })

  it('sans la capacité d’exécution, le lancement est impossible', async () => {
    const fake = api(['view_machines'])
    const w = mountWith(ExecutionLauncher, fake, { initialMachineIds: [ON] })
    await settle()
    await w.find('[data-test=script-body]').setValue('hostname')
    await w.find('[data-context=system]').trigger('click')
    expect(w.find('[data-test=no-capability]').exists()).toBe(true)
    expect(w.find('[data-test=run]').attributes('disabled')).toBeDefined()
  })

  it('ExecutionPanel impose la machine du détail d’appareil (pas de sélecteur)', async () => {
    const fake = api()
    const w = mountWith(ExecutionPanel, fake, { machineId: OFF })
    await settle()
    expect(w.find('[data-machine-row]').exists()).toBe(false)
    expect(w.find('[data-test=offline-warning]').text()).toContain('PC-ATELIER-07')
  })
})
