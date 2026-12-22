// Client d'API simulé pour les tests de pages : chaque route `MÉTHODE /chemin` répond par un gestionnaire,
// tous les appels sont enregistrés. Forme des réponses : celle d'openapi-fetch ({ data } ou { error }).
import { mountSuspended } from '@nuxt/test-utils/runtime'
import { vi } from 'vitest'

import { clearNuxtState, useNuxtApp } from '#imports'

import fr from '../../i18n/locales/fr.json'

export interface FakeResponse {
  data?: unknown
  error?: { code: string; message: string }
  response: Response
}

export type Handler = (options: Record<string, unknown>) => FakeResponse | Promise<FakeResponse>

export interface Call {
  method: string
  path: string
  options: { params?: { path?: Record<string, string>; query?: Record<string, unknown> }; body?: unknown }
}

export function ok(data: unknown, status = 200): FakeResponse {
  return { data, response: new Response(null, { status }) }
}

export function fail(status: number, code: string, message = code): FakeResponse {
  return { error: { code, message }, response: new Response(null, { status }) }
}

export function createFakeClient(routes: Record<string, Handler>) {
  const calls: Call[] = []
  const method = (name: string) =>
    vi.fn(async (path: string, options: Record<string, unknown> = {}) => {
      calls.push({ method: name, path, options: options as Call['options'] })
      const handler = routes[`${name} ${path}`]
      if (!handler) return fail(404, 'not_found')
      return handler(options)
    })
  const client = { GET: method('GET'), POST: method('POST'), PUT: method('PUT'), PATCH: method('PATCH'), DELETE: method('DELETE') }
  return { client, calls, routes, callsTo: (m: string, p: string) => calls.filter((c) => c.method === m && c.path === p) }
}

export const ORG = 'org00000000000000000000000000001'
export const GROUP_A = '0b6f2a52-6a0e-4c43-9a83-1f1a4d0ca001'
export const GROUP_B = '0b6f2a52-6a0e-4c43-9a83-1f1a4d0ca002'

export function machine(i: number, extra: Record<string, unknown> = {}) {
  const n = String(i).padStart(4, '0')
  return {
    id: `0b6f2a52-6a0e-4c43-9a83-1f1a4d0c${n.padStart(4, '0')}`,
    agent_id: 'ab'.repeat(32),
    group_id: GROUP_A,
    hostname: `PC-${n}`,
    agent_version: '0.1.0',
    status: i % 2 === 0 ? 'online' : 'offline',
    enrolled_at: '2026-11-01T10:00:00Z',
    last_seen_at: '2026-11-27T09:00:00Z',
    os_family: 'windows',
    os_name: 'Windows 11 Pro',
    os_version: '23H2',
    domain: 'CORP',
    ...extra,
  }
}

export const GROUPS = [
  { id: GROUP_A, name: 'Siège — Lyon', consent_mode: 'prompt', created_at: '2026-11-01T10:00:00Z' },
  { id: GROUP_B, name: 'Serveurs', consent_mode: 'none', created_at: '2026-11-01T10:00:00Z' },
]

/** Attend que les promesses en cours et le rendu soient passés. */
export async function settle(times = 5): Promise<void> {
  for (let i = 0; i < times; i++) await new Promise((r) => setTimeout(r, 0))
}

export async function waitFor(check: () => boolean, timeoutMs = 2000): Promise<void> {
  const start = Date.now()
  while (!check()) {
    if (Date.now() - start > timeoutMs) throw new Error('condition non atteinte')
    await new Promise((r) => setTimeout(r, 10))
  }
}

const mounted: { unmount: () => void }[] = []

/** `mountSuspended`, avec démontage garanti en fin de test (`resetApp`). */
export async function mount(...args: Parameters<typeof mountSuspended>): ReturnType<typeof mountSuspended> {
  const wrapper = await mountSuspended(...args)
  mounted.push(wrapper)
  return wrapper
}

/** Entre deux tests : démonte tout, vide l'état partagé (useState), console en français. */
export async function resetApp(): Promise<void> {
  while (mounted.length) mounted.pop()?.unmount()
  document.body.innerHTML = ''
  clearNuxtState()
  // Messages français posés directement : la console s'affiche dans sa langue par défaut, quelle que
  // soit la langue du navigateur simulé.
  const i18n = useNuxtApp().$i18n as unknown as { setLocaleMessage: (code: string, messages: unknown) => void; locale: { value: string } }
  i18n.setLocaleMessage('fr', fr)
  i18n.locale.value = 'fr'
}
