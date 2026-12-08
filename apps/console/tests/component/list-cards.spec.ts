// Listes en fiches au téléphone (brandbook v0.3, issue #125) : sous 640 px, les classes `rmm-list*` de
// app/assets/css/list.css passent une liste en grille en fiches empilées. Le test vérifie la feuille dans
// le moteur de happy-dom, aux deux largeurs (fiches à 375 px, grille intacte à 1 280 px), puis que chaque
// écran traité porte le mécanisme : bloc, en-tête, lignes, et l'intitulé de colonne sur chaque valeur.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'

import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import ExecutionHistory from '~/components/ExecutionHistory.vue'
import DeploymentsPage from '~/pages/deployments/index.vue'
import DevicesPage from '~/pages/devices/index.vue'
import ScheduledTasksPage from '~/pages/scheduled-tasks/index.vue'
import { RMM_CLIENT_KEY } from '~/utils/rmm-client'

import { createFakeClient, GROUPS, machine, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true, user: { value: { id: 'u1' } } }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

// Lue sur le disque : dans l'environnement Nuxt, un import `?raw` d'une feuille revient vide.
const listCss = readFileSync(resolve(process.cwd(), 'app/assets/css/list.css'), 'utf8')

const DEP = '6b6b6b6b-0000-4000-8000-000000000001'
const TASK = '7c7c7c7c-0000-4000-8000-000000000001'
const EXEC = '8d8d8d8d-0000-4000-8000-000000000001'

const client = createFakeClient({
  'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
  'GET /machines': () => ok({ items: [machine(1), machine(2)], total: 2, next_offset: null }),
  'GET /deployments': () =>
    ok({
      items: [
        {
          id: DEP,
          name: 'Navigateur',
          kind: 'package',
          status: 'running',
          package: { id: 'p1', name: 'Firefox', version: '133.0' },
          update_ids: [],
          counts: { total: 4, pending: 1, running: 1, succeeded: 1, failed: 1, offline: 0, cancelled: 0, not_applicable: 0 },
          start_at: '2026-12-01T09:00:00Z',
          created_at: '2026-12-01T09:00:00Z',
        },
      ],
      next_offset: null,
    }),
  'GET /scheduled-tasks': () =>
    ok({
      items: [{ id: TASK, name: 'Nettoyage', script_name: 'nettoyage.ps1', cron: '0 3 * * *', timezone: 'Europe/Paris', next_run_at: '2026-12-09T02:00:00Z', enabled: true }],
      next_offset: null,
    }),
  'GET /executions': () =>
    ok({
      items: [{ id: EXEC, script: 'Get-Date', shell: 'powershell', context: 'system', author: 'u1', created_at: '2026-12-01T09:00:00Z' }],
      next_offset: null,
    }),
})

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'manage_machines', 'run_commands', 'manage_packages']
  h.client = client.client
  await resetApp()
})
afterEach(async () => {
  document.head.querySelector('style[data-test="list-css"]')?.remove()
  await resetApp()
})

/** La feuille des fiches, après deux doublures des utilitaires de Tailwind qu'elle doit écraser (dans la
 *  console, ils sont dans `@layer utilities`, sous toute règle hors couche ; ici, avant elle à poids égal). */
function injectListCss() {
  const style = document.createElement('style')
  style.dataset.test = 'list-css'
  style.textContent = `.grid { display: grid; } .min-w-1040 { min-width: 1040px; }\n${listCss}`
  document.head.appendChild(style)
}

function setWidth(width: number) {
  ;(window as unknown as { happyDOM: { setViewport(v: { width: number; height: number }): void } }).happyDOM.setViewport({ width, height: 800 })
}

function sampleList(): HTMLElement {
  const root = document.createElement('div')
  root.innerHTML = `
    <div class="rmm-list min-w-1040">
      <div class="rmm-list__head" data-test="head"><span>Nom</span><span>État</span></div>
      <div class="rmm-list__head rmm-list__head--tools" data-test="tools"><button class="rmm-list__keep" data-test="keep"></button><span data-test="tools-label">Nom</span></div>
      <div class="rmm-list__row grid" data-test="row">
        <button class="rmm-list__inline" data-test="inline"></button>
        <span data-test="title">PC-0001</span>
        <span data-label="État" data-test="cell">En ligne</span>
        <span class="rmm-list__desktop" data-test="chevron"></span>
      </div>
    </div>`
  document.body.appendChild(root)
  return root
}

describe('mécanisme des fiches (app/assets/css/list.css)', () => {
  it('toutes les règles sont sous la requête de 640 px', () => {
    const outside = listCss.replace(/\/\*[\s\S]*?\*\//g, '').replace(/@media \(max-width: 639\.98px\) \{[\s\S]*\}\s*$/, '').trim()
    expect(outside).toBe('')
    expect(listCss).toContain('@media (max-width: 639.98px)')
  })

  it('375 px : fiches empilées, en-tête masqué à l’écran, case de page gardée, chevron masqué', () => {
    injectListCss()
    setWidth(375)
    const root = sampleList()
    const q = (t: string) => root.querySelector<HTMLElement>(`[data-test="${t}"]`)!
    expect(window.matchMedia('(max-width: 639.98px)').matches).toBe(true)
    expect(getComputedStyle(q('row')).display).toBe('flex')
    expect(getComputedStyle(q('row')).flexWrap).toBe('wrap')
    expect(getComputedStyle(root.querySelector('.rmm-list')!).minWidth).toBe('0')
    expect(getComputedStyle(q('head')).position).toBe('absolute')
    expect(getComputedStyle(q('tools')).display).toBe('flex')
    expect(getComputedStyle(q('keep')).position).not.toBe('absolute')
    expect(getComputedStyle(q('tools-label')).position).toBe('absolute')
    expect(getComputedStyle(q('chevron')).display).toBe('none')
    expect(getComputedStyle(q('cell')).flexBasis).toBe('100%')
    expect(getComputedStyle(q('inline')).flexBasis).toBe('auto')
    expect(getComputedStyle(q('title')).flexBasis).toBe('0px')
  })

  it('1 280 px : la grille reste telle quelle', () => {
    injectListCss()
    setWidth(1280)
    const root = sampleList()
    const q = (t: string) => root.querySelector<HTMLElement>(`[data-test="${t}"]`)!
    expect(window.matchMedia('(max-width: 639.98px)').matches).toBe(false)
    expect(getComputedStyle(q('row')).display).toBe('grid')
    expect(getComputedStyle(root.querySelector('.rmm-list')!).minWidth).toBe('1040px')
    expect(getComputedStyle(q('head')).position).not.toBe('absolute')
    expect(getComputedStyle(q('chevron')).display).not.toBe('none')
  })
})

/** Chaque ligne de données : une cellule-titre, puis des valeurs qui portent l'intitulé de leur colonne. */
function expectCards(root: Element, rowSelector: string, labels: string[]) {
  expect(root.querySelector('.rmm-list')).not.toBeNull()
  expect(root.querySelector('.rmm-list .rmm-list__head')).not.toBeNull()
  const rows = [...root.querySelectorAll(rowSelector)]
  expect(rows.length).toBeGreaterThan(0)
  for (const row of rows) {
    expect(row.classList.contains('rmm-list__row')).toBe(true)
    const cells = [...row.children].filter((c) => !['rmm-list__inline', 'rmm-list__desktop', 'rmm-list__actions'].some((k) => c.classList.contains(k)))
    const [title, ...values] = cells
    expect(title?.getAttribute('data-label')).toBeNull()
    expect(values.map((c) => c.getAttribute('data-label'))).toEqual(labels)
  }
}

function vueFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return vueFiles(p)
    return p.endsWith('.vue') ? [p] : []
  })
}

describe('écrans en fiches', () => {
  it('aucune liste à largeur minimale hors du mécanisme', () => {
    // Bloc qu'une carte fait défiler : `<div class="min-w-[960px]">` sans `rmm-list` déborderait au téléphone.
    const app = resolve(process.cwd(), 'app')
    const offenders = vueFiles(app).flatMap((file) =>
      [...readFileSync(file, 'utf8').matchAll(/class="min-w-\[\d+px\]([^"]*)"/g)].filter((m) => !m[1]!.includes('rmm-list')).map(() => relative(app, file)),
    )
    expect(offenders).toEqual([])
  })

  it('Appareils', async () => {
    const w = await mount(DevicesPage, { route: '/devices' })
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 2)
    expectCards(w.element.parentElement!, '[data-test="device-row"]', ['Groupe', 'Système', 'Agent', 'Dernière activité', 'État'])
    expect(w.get('[data-test="select-page"]').classes()).toContain('rmm-list__keep')
    expect(w.find('.rmm-list__head--tools').exists()).toBe(true)
  })

  it('Exécutions (historique)', async () => {
    const w = await mount(ExecutionHistory, { global: { provide: { [RMM_CLIENT_KEY as symbol]: client.client } } })
    await waitFor(() => w.findAll('[data-execution]').length === 1)
    expectCards(w.element.parentElement!, '[data-execution]', ['Script', 'Interpréteur', 'Contexte d’exécution', 'Auteur'])
  })

  it('Déploiements', async () => {
    const w = await mount(DeploymentsPage, { route: '/deployments' })
    await waitFor(() => w.findAll('[data-test="deployment-row"]').length === 1)
    expectCards(w.element.parentElement!, '[data-test="deployment-row"]', ['Contenu', 'État', 'Avancement', 'Départ'])
  })

  it('Tâches planifiées', async () => {
    const w = await mount(ScheduledTasksPage, { route: '/scheduled-tasks' })
    await waitFor(() => w.findAll('[data-test="task-row"]').length === 1)
    expectCards(w.element.parentElement!, '[data-test="task-row"]', ['Script', 'Récurrence', 'Prochain passage', 'État'])
  })
})
