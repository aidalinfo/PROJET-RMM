// @vitest-environment happy-dom
// `useCapabilities` : avec l'organisation active fournie par la coque, `/me` part dès qu'elle est connue
// (chargement direct d'une page) et repart quand elle change ; une réponse dépassée est ignorée. Sans
// elle (composant monté seul), un seul chargement immédiat.
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it } from 'vitest'
import { defineComponent, h, ref, type Ref } from 'vue'

import { ACTIVE_ORGANIZATION, useCapabilities } from '../../app/composables/useCapabilities'
import { RMM_CLIENT_KEY } from '../../app/utils/rmm-client'
import { fakeApi, json, route, type FakeApi } from './support/fake-api'

const ORG_A = 'org00000000000000000000000000001'
const ORG_B = 'org00000000000000000000000000002'

const Probe = defineComponent({
  setup() {
    const { has, capabilities } = useCapabilities()
    return () => h('span', { 'data-test': 'caps' }, capabilities.value === null ? 'null' : String(has('run_commands')))
  },
})

const wrappers: { unmount: () => void }[] = []
afterEach(() => {
  while (wrappers.length) wrappers.pop()?.unmount()
})

function mountProbe(api: FakeApi, organization?: Ref<string | null>) {
  const provide: Record<symbol, unknown> = { [RMM_CLIENT_KEY as symbol]: api.client }
  if (organization) provide[ACTIVE_ORGANIZATION as symbol] = organization
  const w = mount(Probe, { global: { provide } })
  wrappers.push(w)
  return w
}

async function settle() {
  for (let i = 0; i < 6; i++) {
    await flushPromises()
    await new Promise((resolve) => setTimeout(resolve, 0))
  }
}

describe('useCapabilities', () => {
  it('organisation inconnue au montage : rien n’est demandé, puis /me une fois quand elle est connue', async () => {
    const org = ref<string | null>(null)
    const api = fakeApi([route('GET', '/me', () => json({ user_id: 'u1', email: 'a@b.fr', organization_id: org.value, role: 'owner', capabilities: ['run_commands'], client_ip: '127.0.0.1' }))])
    const w = mountProbe(api, org)
    await settle()
    expect(api.calls('GET', '/me')).toHaveLength(0)
    expect(w.get('[data-test="caps"]').text()).toBe('null')

    org.value = ORG_A
    await settle()
    expect(api.calls('GET', '/me')).toHaveLength(1)
    expect(w.get('[data-test="caps"]').text()).toBe('true')
  })

  it('changement d’organisation : capacités rechargées, réponse de l’ancienne arrivée après coup ignorée', async () => {
    const org = ref<string | null>(ORG_A)
    const pending: (() => void)[] = []
    const api = fakeApi([
      route('GET', '/me', async () => {
        const forOrg = org.value
        if (forOrg === ORG_A) await new Promise<void>((r) => pending.push(r))
        return json({ user_id: 'u1', email: 'a@b.fr', organization_id: forOrg, role: 'owner', capabilities: forOrg === ORG_A ? ['run_commands'] : ['view_machines'], client_ip: '127.0.0.1' })
      }),
    ])
    const w = mountProbe(api, org)
    await settle()
    expect(pending).toHaveLength(1)

    org.value = ORG_B
    await settle()
    expect(w.get('[data-test="caps"]').text()).toBe('false')
    pending.forEach((release) => release())
    await settle()
    expect(w.get('[data-test="caps"]').text()).toBe('false')
    expect(api.calls('GET', '/me')).toHaveLength(2)
  })

  it('sans organisation fournie (composant monté seul) : un seul chargement immédiat', async () => {
    const api = fakeApi([route('GET', '/me', () => json({ user_id: 'u1', email: 'a@b.fr', organization_id: 'o1', role: 'owner', capabilities: ['run_commands'], client_ip: '127.0.0.1' }))])
    const w = mountProbe(api)
    await settle()
    expect(api.calls('GET', '/me')).toHaveLength(1)
    expect(w.get('[data-test="caps"]').text()).toBe('true')
  })
})
