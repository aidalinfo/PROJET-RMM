// @vitest-environment happy-dom
// Bibliothèque de scripts (lot 2) : ajout, modification (seuls les champs changés), suppression,
// lancement ; actions masquées selon les capacités.
import { afterEach, describe, expect, it } from 'vitest'

import ScriptLibrary from '../../app/components/ScriptLibrary.vue'
import { fakeApi, json, me, route } from './support/fake-api'
import { missingKeys, mountWith, settle } from './support/mount'

const S = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc'
const script = { id: S, name: 'Espace disque', description: 'Espace libre', shell: 'powershell', body: 'Get-PSDrive', created_by: 'u1', created_at: '2026-11-01T10:00:00Z', updated_at: '2026-11-02T10:00:00Z' }

function setup(capabilities: string[]) {
  const bodies: { method: string; body: unknown }[] = []
  const fake = fakeApi([
    me(capabilities),
    route('GET', '/scripts', () => json({ items: [script], next_offset: null })),
    route('POST', '/scripts', async (r) => {
      const body = await r.json()
      bodies.push({ method: 'POST', body })
      return json({ ...script, ...(body as object), id: 'ffffffff-ffff-4fff-8fff-ffffffffffff' }, 201)
    }),
    route('PATCH', `/scripts/${S}`, async (r) => {
      const body = await r.json()
      bodies.push({ method: 'PATCH', body })
      return json({ ...script, ...(body as object) })
    }),
    route('DELETE', `/scripts/${S}`, () => new Response(null, { status: 204 })),
  ])
  return { fake, bodies }
}

afterEach(() => {
  expect(missingKeys).toEqual([])
  document.body.innerHTML = ''
})

describe('ScriptLibrary', () => {
  it('ajoute un script', async () => {
    const { fake, bodies } = setup(['manage_scripts', 'run_commands'])
    const w = mountWith(ScriptLibrary, fake)
    await settle()
    await w.find('[data-test=new-script]').trigger('click')
    expect(w.find('[data-test=modal-primary]').attributes('disabled')).toBeDefined()
    await w.find('[data-test=script-name]').setValue('Redémarrer le spouleur')
    await w.find('[data-test=script-shell]').setValue('cmd')
    await w.find('[data-test=script-body]').setValue('net stop spooler && net start spooler')
    await w.find('[data-test=modal-primary]').trigger('click')
    await settle()
    expect(bodies).toEqual([{ method: 'POST', body: { name: 'Redémarrer le spouleur', description: '', shell: 'cmd', body: 'net stop spooler && net start spooler' } }])
    expect(w.find('[role=status]').text()).toContain('Redémarrer le spouleur')
  })

  it('modifie seulement les champs changés, puis supprime', async () => {
    const { fake, bodies } = setup(['manage_scripts'])
    const w = mountWith(ScriptLibrary, fake)
    await settle()
    await w.find('[data-test=edit-script]').trigger('click')
    await w.find('[data-test=script-body]').setValue('Get-PSDrive -PSProvider FileSystem')
    await w.find('[data-test=modal-primary]').trigger('click')
    await settle()
    expect(bodies).toEqual([{ method: 'PATCH', body: { body: 'Get-PSDrive -PSProvider FileSystem' } }])

    await w.find('[data-test=delete-script]').trigger('click')
    expect(w.find('[data-test=modal]').text()).toContain('Espace disque')
    await w.find('[data-test=modal-primary]').trigger('click')
    await settle()
    expect(fake.calls('DELETE', `/scripts/${S}`)).toHaveLength(1)
  })

  it('lance un script et masque la gestion sans la capacité dédiée', async () => {
    const { fake } = setup(['run_commands'])
    const w = mountWith(ScriptLibrary, fake)
    await settle()
    expect(w.find('[data-test=new-script]').exists()).toBe(false)
    expect(w.find('[data-test=delete-script]').exists()).toBe(false)
    await w.find('[data-test=run-script]').trigger('click')
    expect((w.emitted('run')?.[0]?.[0] as { id: string }).id).toBe(S)
  })
})
