// Listes en fiches au téléphone (brandbook v0.3, issue #125) : sous 640 px, les classes `rmm-list*` de
// app/assets/css/list.css passent une liste en grille en fiches empilées. Le test vérifie la feuille dans
// le moteur de happy-dom, aux deux largeurs (fiches à 375 px, grille intacte à 1 280 px), puis que chaque
// écran traité porte le mécanisme : bloc, en-tête, lignes, et l'intitulé de colonne sur chaque valeur.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'

import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { useRouter } from '#imports'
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
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), canStop: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true, user: { value: { id: 'u1' } } }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

// Lue sur le disque : dans l'environnement Nuxt, un import `?raw` d'une feuille revient vide.
const listCss = readFileSync(resolve(process.cwd(), 'app/assets/css/list.css'), 'utf8')
// Ligne dense (main.css, chargée après list.css) : jetons et règle, reprises telles quelles.
const mainCss = readFileSync(resolve(process.cwd(), 'app/assets/css/main.css'), 'utf8')
const denseCss = [
  `:root { ${mainCss.match(/--row-dense: [^;]+;/)![0]} ${mainCss.match(/--row-dense-pad: [^;]+;/)![0]} }`,
  mainCss.match(/\.rmm-list__row--dense \{[^}]*\}/)![0],
].join('\n')

const DEP = '6b6b6b6b-0000-4000-8000-000000000001'
const TASK = '7c7c7c7c-0000-4000-8000-000000000001'
const EXEC = '8d8d8d8d-0000-4000-8000-000000000001'
const EXEC2 = '8d8d8d8d-0000-4000-8000-000000000002'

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
      items: [
        { id: EXEC, script: 'Get-Date', shell: 'powershell', context: 'system', author: 'u1', created_at: '2026-12-01T09:00:00Z', results: { total: 4, succeeded: 3, failed: 1, active: 0, offline: 0, queued: 0, cancelled: 0 } },
        { id: EXEC2, script: 'Restart-Service -Name Spooler', shell: 'bash', context: 'logged_on_user', author: 'u1', created_at: '2026-12-01T10:00:00Z', results: { total: 2, succeeded: 2, failed: 0, active: 0, offline: 0, queued: 0, cancelled: 0 } },
      ],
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
  style.textContent = `.grid { display: grid; } .min-w-1040 { min-width: 1040px; }\n${listCss}\n${denseCss}`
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
      <div class="rmm-list__row rmm-list__row--dense grid" data-test="row">
        <button class="rmm-list__inline" data-test="inline"></button>
        <span data-test="title">PC-0001</span>
        <span data-label="État" data-test="cell">En ligne</span>
        <span class="rmm-list__desktop" data-test="chevron"></span>
      </div>
    </div>`
  document.body.appendChild(root)
  return root
}

/** Un vrai `<table>` sur le mécanisme (enregistrements de terminal) : le retrait est porté par les cellules. */
function sampleTable(): HTMLElement {
  const root = document.createElement('div')
  root.innerHTML = `
    <table class="rmm-list" data-test="table">
      <thead class="rmm-list__head" data-test="thead"><tr><th>Ouverte le</th><th>Appareil</th></tr></thead>
      <tbody data-test="tbody">
        <tr class="rmm-list__row" data-test="tr"><td class="px-5" data-test="td-title">30/11</td><td class="px-5" data-label="Appareil" data-test="td">PC-01</td></tr>
      </tbody>
    </table>`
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
    // La fiche reprend son espacement : la densité de 40 px ne vaut qu'au bureau.
    expect(getComputedStyle(q('row')).paddingTop).toBe('14px')
    expect(getComputedStyle(q('row')).minHeight).toBe('0')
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
    // Ligne dense (#117) : 40 px au bureau.
    expect(getComputedStyle(q('row')).minHeight).toBe('40px')
    expect(getComputedStyle(q('row')).paddingTop).toBe('6px')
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
    // Listes principales denses (#117) : lignes de 40 px au bureau, sans espacement vertical propre.
    expect(row.classList.contains('rmm-list__row--dense')).toBe(true)
    expect([...row.classList].filter((c) => /^py-/.test(c))).toEqual([])
    const cells = [...row.children].filter((c) => !['rmm-list__inline', 'rmm-list__desktop', 'rmm-list__actions'].some((k) => c.classList.contains(k)))
    const [title, ...values] = cells
    expect(title?.getAttribute('data-label')).toBeNull()
    expect(values.map((c) => c.getAttribute('data-label'))).toEqual(labels)
  }
}

/** Fiche sans intitulés (recette du 8/12, #125, point 5) : aucune valeur visible au téléphone ne porte
 *  d'intitulé de colonne ; un titre, éventuellement l'état, et une ligne 2 `rmm-list__meta`. */
function expectPlainCards(root: Element, rowSelector: string) {
  const rows = [...root.querySelectorAll(rowSelector)]
  expect(rows.length).toBeGreaterThan(0)
  for (const row of rows) {
    expect(row.classList.contains('rmm-list__row')).toBe(true)
    expect(row.querySelector(':scope > .rmm-list__name')).not.toBeNull()
    expect(row.querySelector(':scope > .rmm-list__meta')).not.toBeNull()
    const labelled = [...row.children].filter((c) => c.hasAttribute('data-label') && !c.classList.contains('rmm-list__desktop') && !c.classList.contains('rmm-list__state'))
    expect(labelled.map((c) => c.getAttribute('data-label'))).toEqual([])
  }
}

function vueFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return vueFiles(p)
    return p.endsWith('.vue') ? [p] : []
  })
}

/** Fiche qui s'ouvre (ligne `<a>`), avec nom, état, titre, valeur et action (arbitrages de design, #125). */
function sampleOpening(): HTMLElement {
  const root = document.createElement('div')
  root.innerHTML = `
    <div class="rmm-list">
      <a href="#" class="rmm-list__row grid" data-test="row">
        <span class="rmm-list__name" data-test="name"><span class="rmm-list__title" data-test="title">PC-COMPTA-0001</span></span>
        <span data-label="Système" data-test="value">Windows 11 Professionnel</span>
        <span class="rmm-list__state" data-label="État" data-test="state">En ligne</span>
        <span class="rmm-list__actions"><button data-test="action"></button></span>
      </a>
      <div class="rmm-list__row grid" data-test="plain"><span>Fenêtre</span><span data-label="Jours" data-test="plain-value">lundi, mardi</span></div>
    </div>`
  document.body.appendChild(root)
  return root
}

describe('arbitrages de design des fiches (#125)', () => {
  it('375 px : état sur la ligne du nom, titre sur 2 lignes, valeurs sur 1 ligne, actions de 44 px', () => {
    injectListCss()
    setWidth(375)
    const root = sampleOpening()
    const q = (t: string) => getComputedStyle(root.querySelector<HTMLElement>(`[data-test="${t}"]`)!)
    expect(q('name').order).toBe('0')
    expect(q('name').flexBasis).toBe('0px')
    expect(q('state').order).toBe('1')
    expect(q('state').flexBasis).toBe('auto')
    expect(q('value').order).toBe('2')
    // happy-dom ne restitue pas `-webkit-line-clamp` : la limite de 2 lignes se lit dans la feuille.
    expect(listCss).toMatch(/\.rmm-list__title \{[^}]*-webkit-line-clamp: 2;/)
    expect(q('title').whiteSpace).toBe('normal')
    expect(q('title').overflow).toBe('hidden')
    expect(q('value').whiteSpace).toBe('nowrap')
    expect(q('value').textOverflow).toBe('ellipsis')
    expect(q('action').minHeight).toBe('44px')
    expect(q('action').minWidth).toBe('44px')
    // Une fiche qui ne s'ouvre pas garde ses valeurs entières (pas de détail où les retrouver).
    expect(q('plain-value').whiteSpace).not.toBe('nowrap')
  })

  it('1 280 px : rien ne change', () => {
    injectListCss()
    setWidth(1280)
    const root = sampleOpening()
    const q = (t: string) => getComputedStyle(root.querySelector<HTMLElement>(`[data-test="${t}"]`)!)
    expect(q('state').order).not.toBe('1')
    expect(q('value').whiteSpace).not.toBe('nowrap')
    expect(q('action').minHeight).not.toBe('44px')
  })

  it('375 px : `rmm-list__clamp` limite le titre à 2 lignes même hors fiche qui s’ouvre, sans toucher au blanc', () => {
    injectListCss()
    setWidth(375)
    const root = document.createElement('div')
    root.innerHTML = `<div class="rmm-list"><div class="rmm-list__row grid"><span class="rmm-list__state" data-test="time">10:00:05</span><span class="rmm-list__name rmm-list__title rmm-list__clamp" style="white-space: pre-wrap" data-test="text">Get-Process  |  Sort CPU</span></div></div>`
    document.body.appendChild(root)
    const q = (t: string) => getComputedStyle(root.querySelector<HTMLElement>(`[data-test="${t}"]`)!)
    expect(q('text').overflow).toBe('hidden')
    expect(q('text').whiteSpace).toBe('pre-wrap')
    expect(q('text').order).toBe('0')
    expect(q('time').order).toBe('1')
    expect(listCss).toMatch(/\.rmm-list__title\.rmm-list__clamp \{[^}]*-webkit-line-clamp: 2;/)
  })

  it('le coin n’accueille jamais une action', () => {
    const app = resolve(process.cwd(), 'app')
    const offenders = vueFiles(app).flatMap((file) =>
      [...readFileSync(file, 'utf8').matchAll(/<(button|a|NuxtLink)\b[^>]*rmm-list__corner/g)].map(() => relative(app, file)),
    )
    expect(offenders).toEqual([])
  })
})

describe('mécanisme des fiches sur un <table>', () => {
  function injectTableCss() {
    const style = document.createElement('style')
    style.dataset.test = 'list-css'
    style.textContent = `.px-5 { padding-left: 20px; padding-right: 20px; }\n${listCss}`
    document.head.appendChild(style)
  }

  it('375 px : table et corps en blocs, ligne en fiche, retrait porté par la ligne', () => {
    injectTableCss()
    setWidth(375)
    const root = sampleTable()
    const q = (t: string) => root.querySelector<HTMLElement>(`[data-test="${t}"]`)!
    expect(getComputedStyle(q('table')).display).toBe('block')
    expect(getComputedStyle(q('tbody')).display).toBe('block')
    expect(getComputedStyle(q('thead')).position).toBe('absolute')
    expect(getComputedStyle(q('tr')).display).toBe('flex')
    expect(getComputedStyle(q('tr')).paddingLeft).toBe('20px')
    expect(getComputedStyle(q('td')).paddingLeft).toBe('0px')
    expect(getComputedStyle(q('td')).flexBasis).toBe('100%')
  })

  it('1 280 px : le tableau reste un tableau', () => {
    injectTableCss()
    setWidth(1280)
    const root = sampleTable()
    const q = (t: string) => root.querySelector<HTMLElement>(`[data-test="${t}"]`)!
    expect(getComputedStyle(q('table')).display).not.toBe('block')
    expect(getComputedStyle(q('tr')).display).not.toBe('flex')
    expect(getComputedStyle(q('thead')).position).not.toBe('absolute')
    expect(getComputedStyle(q('td')).paddingLeft).toBe('20px')
  })
})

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
    // Recette du 8/12 (#125, point 5) : plus d'intitulés empilés ; le nom en titre, l'état à droite, puis
    // une ligne 2 sans intitulé « Système · Dernière activité ».
    expectPlainCards(w.element.parentElement!, '[data-test="device-row"]')
    expect(w.get('[data-test="select-page"]').classes()).toContain('rmm-list__keep')
    expect(w.find('.rmm-list__head--tools').exists()).toBe(true)
    const row = w.get('[data-test="device-row"]')
    expect(row.findAll('.rmm-list__desktop[data-label]').map((c) => c.attributes('data-label'))).toEqual(['Groupe', 'Système', 'Agent', 'Dernière activité'])
    expect(row.get('.rmm-list__state').attributes('data-label')).toBe('État')
    expect(row.get('[data-test="device-meta"]').text()).toMatch(/^Windows 11 Pro 23H2 · .+/)
    expect(row.get('.rmm-list__name .rmm-list__link').classes()).toContain('rmm-list__title')
    expect(row.get('.rmm-list__link').text()).toBe('PC-0001')
    // La case n'ouvre pas la fiche : elle coche seulement.
    const path = useRouter().currentRoute.value.path
    await row.get('[role="checkbox"]').trigger('click')
    await waitFor(() => row.get('[role="checkbox"]').attributes('aria-checked') === 'true')
    expect(useRouter().currentRoute.value.path).toBe(path)
  })

  it('Exécutions (historique) : colonne Résultat, rouge d’erreur dès un échec ; fiche sans intitulés', async () => {
    const w = await mount(ExecutionHistory, { global: { provide: { [RMM_CLIENT_KEY as symbol]: client.client } } })
    await waitFor(() => w.findAll('[data-execution]').length === 2)
    expectPlainCards(w.element.parentElement!, '[data-execution]')
    expect(w.find('.rmm-list__head').text()).toContain('Résultat')
    const [failed, passed] = w.findAll('[data-execution]')
    // Titre : le script en police mono ; état en haut à droite : le résultat.
    expect(failed!.get('.rmm-list__name').classes()).toEqual(expect.arrayContaining(['rmm-list__title', 'font-mono']))
    expect(failed!.get('.rmm-list__name').text()).toBe('Get-Date')
    // Arbitrage 1 : « x/y réussis », puis les comptes non nuls ; seul « 1 échec » passe en rouge d'erreur.
    const segments = (row: typeof failed) => row!.findAll('[data-segment]').map((seg) => [seg.attributes('data-segment'), seg.text().replace(/\s*·$/, '')])
    expect(segments(failed)).toEqual([['succeeded', '3/4 réussis'], ['failed', '1 échec']])
    expect(failed!.get('[data-segment="failed"]').classes()).toContain('text-(--err)')
    // Un segment ne se coupe jamais en son milieu (recette du 9/12, écart O).
    expect(failed!.findAll('[data-segment]').every((seg) => seg.classes().includes('whitespace-nowrap'))).toBe(true)
    expect(failed!.get('[data-segment="succeeded"]').classes()).not.toContain('text-(--err)')
    expect(failed!.find('[data-test="result-running"]').exists()).toBe(false)
    expect(segments(passed)).toEqual([['succeeded', '2/2 réussis']])
    // Une réussite reste neutre, jamais en vert (règle F).
    expect(passed!.get('.rmm-list__state').html()).not.toMatch(/--ok/)
    // Ligne 2 sans intitulé : interpréteur, contexte, heure.
    expect(failed!.get('[data-test="execution-meta"]').text()).toMatch(/^PowerShell · SYSTEM · .+/)
    expect(passed!.get('[data-test="execution-meta"]').text()).toMatch(/^Bash · Utilisateur connecté · .+/)
  })

  it('Bibliothèque de scripts et Utilisateurs : ligne 2 sans intitulé', () => {
    // Montés ailleurs (script-library, users) : ici, la structure lue dans le gabarit.
    const library = readFileSync(resolve(process.cwd(), 'app/components/ScriptLibrary.vue'), 'utf8')
    expect(library).toContain('<span class="rmm-list__meta sm:hidden" data-test="script-meta">')
    expect(library).toContain('<span class="rmm-list__desktop" :data-label="t(\'scripts.columns.shell\')">')
    // En-têtes alignés sur les lignes : aucune colonne en `auto`, la colonne d'actions a sa largeur (écart H).
    const libraryCols = /const cols = '(grid-cols-\[[^']+\])'/.exec(library)?.[1]
    expect(libraryCols).toBeDefined()
    expect(libraryCols).not.toMatch(/auto/)
    const users = readFileSync(resolve(process.cwd(), 'app/pages/users.vue'), 'utf8')
    expect(users).toContain('data-test="member-meta"')
    expect(users).toContain('data-test="invitation-meta"')
    // Arbitrage 4 : en haut à droite l'état du compte (Actif, Désactivé ; Invité) ; le rôle passe en ligne 2
    // avec la double authentification (orange si elle n'est pas activée), et reste une colonne au bureau.
    // État du compte au téléphone (coin haut droit) et au bureau (à côté du nom), pour les administrateurs.
    expect(users).toContain('<span v-if="accountPill(m.disabled ? \'disabled\' : \'active\', canManage)" class="rmm-list__state sm:hidden" data-test="member-account-state">')
    expect(users).toContain('<span v-if="accountPill(\'invited\', canManage)" class="rmm-list__state sm:hidden" data-test="invitation-account-state">')
    expect(users).toMatch(/v-if="accountPill\(m\.disabled \? 'disabled' : 'active', canManage\)" class="max-sm:hidden [^"]*" [^>]*data-test="member-account-pill"/)
    expect(users).toMatch(/v-if="accountPill\('invited', canManage\)" class="max-sm:hidden [^"]*" [^>]*data-test="invitation-account-pill"/)
    expect(users.match(/class="rmm-list__desktop" :data-label="\$t\('users.columns.role'\)"/g)).toHaveLength(2)
    expect(users).toMatch(/data-test="member-meta">\{\{ roleLabel\(m.role\) \}\}.*text-\(--warn\)/)
    expect(users).toContain('data-test="invitation-meta">{{ roleLabel(inv.role) }} · ')
    expect(users.match(/rmm-list__desktop[^"]*" :data-label="\$t\('users.columns.(twoFactor|lastSignIn)'\)"/g)).toHaveLength(4)
    // Recette du 9/12 : « Désactivé » en gris, pas en orange (écart K) ; « Annuler l'invitation » dans le
    // « ⋯ » de la ligne, jamais en croix seule (écart A).
    expect(users).toMatch(/disabled: 'bg-\(--surface-2\) text-\(--text-2\)'/)
    expect(users).not.toContain('@click="cancelInvitation(inv)"')
    expect(users).toMatch(/data-test="invitation-actions"><RmmMoreMenu :items="invitationMenu\(inv\)"/)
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

/* Grilles compactes gardées en grille au téléphone (#125) : FileBrowser, exécution en direct, Audit,
   versions d'agents de la page Serveur. happy-dom ne calcule pas la mise en page : on refait le compte
   de la largeur à 375 px depuis le gabarit écrit dans le composant (pistes fixes, gouttières, retraits),
   en retenant la variante `max-sm:` quand elle existe. Ce qui reste doit laisser de la place au nom. */
const PHONE_CONTENT = 375 - 2 * 16 // marges de la coque sous 960 px (layouts/default.vue, px-4)

function gridClasses(file: string, marker: string): string[] {
  const source = readFileSync(resolve(process.cwd(), file), 'utf8')
  const found = [...source.matchAll(/class="([^"]*grid-cols-\[[^"]*)"/g)].map((m) => m[1]!).find((c) => c.includes(marker))
  expect(found, `${file} : ${marker}`).toBeDefined()
  return found!.split(/\s+/)
}

/** Largeur laissée à la piste souple (`minmax(0,1fr)`) à 375 px ; `auto` vaut l'estimation donnée, dans l'ordre. */
function phoneRemainder(classes: string[], autos: number[]): number {
  const pick = (re: RegExp) => {
    const phone = classes.find((c) => c.startsWith('max-sm:') && re.test(c.slice(7)))
    return (phone ?? classes.find((c) => re.test(c)))?.replace(/^max-sm:/, '')
  }
  const tracks = /^grid-cols-\[(.+)\]$/.exec(pick(/^grid-cols-\[/) ?? '')![1]!.split('_')
  const gap = pick(/^gap-x-/) ?? pick(/^gap-\d/) ?? 'gap-0'
  const gapPx = Number(/(\d+(?:\.\d+)?)/.exec(gap)![1]) * 4
  const padPx = Number(/^px-(\d+)$/.exec(pick(/^px-\d+$/) ?? 'px-0')![1]) * 4
  let auto = 0
  const fixed = tracks.reduce((sum, track) => {
    if (track === 'auto') return sum + autos[auto++]!
    const px = /^(\d+)px$/.exec(track)
    return sum + (px ? Number(px[1]) : 0)
  }, 0)
  return PHONE_CONTENT - 2 * padPx - (tracks.length - 1) * gapPx - fixed
}

describe('grilles compactes à 375 px (vérifiées par calcul)', () => {
  it('explorateur de fichiers : taille à droite, date sous le nom', () => {
    for (const marker of ['text-small font-medium', 'cursor-pointer']) {
      const classes = gridClasses('app/components/FileBrowser.vue', marker)
      expect(phoneRemainder(classes, [80])).toBeGreaterThanOrEqual(150)
    }
    // Design (#125) : ligne 2, la date sous le nom, en petit texte gris ; pas de fiches, la liste reste dense.
    expect(readFileSync(resolve(process.cwd(), 'app/components/FileBrowser.vue'), 'utf8')).toContain('text-(--text-2) max-sm:col-start-2 max-sm:text-small" data-test="files-modified"')
  })

  it('exécution en direct : code et durée sous le nom', () => {
    // Rangée d'un appareil (bouton dépliable) ; `auto` : la pastille d'état.
    expect(phoneRemainder(gridClasses('app/components/ExecutionLive.vue', '20px_minmax'), [110])).toBeGreaterThanOrEqual(120)
    expect(readFileSync(resolve(process.cwd(), 'app/components/ExecutionLive.vue'), 'utf8')).toContain('max-sm:col-start-2" :class="exitCodeIsRed(run) ? \'text-(--err)!\' : \'\'" data-test="exit-code"')
  })

  it('Audit : la colonne centrale tient, et les identifiants insécables y passent à la ligne', () => {
    expect(phoneRemainder(gridClasses('app/pages/audit.vue', '56px_32px'), [90])).toBeGreaterThanOrEqual(70)
    expect(readFileSync(resolve(process.cwd(), 'app/pages/audit.vue'), 'utf8')).toContain('min-w-0 flex flex-col gap-0.5 [overflow-wrap:anywhere]')
  })

  it('page Serveur, versions d’agents : tient sans changement', () => {
    for (const marker of ['px-6 py-2 ', 'px-6 py-2.5']) {
      expect(phoneRemainder(gridClasses('app/pages/server/index.vue', `minmax(0,1fr)_90px_90px] gap-3 ${marker}`), [])).toBeGreaterThanOrEqual(80)
    }
  })
})

describe('ligne 2 sans intitulé (`rmm-list__meta`, recette du 8/12, #125)', () => {
  function sampleMeta(): HTMLElement {
    const root = document.createElement('div')
    root.innerHTML = `<div class="rmm-list"><a href="#" class="rmm-list__row grid"><span class="rmm-list__name rmm-list__title" data-test="title">PC-ACCUEIL-01</span><span class="rmm-list__desktop" data-label="Système" data-test="cell">Windows 11</span><span class="rmm-list__state" data-test="state">En ligne</span><span class="rmm-list__meta" data-test="meta">Windows 11 Pro 24H2 · Maintenant</span></a></div>`
    document.body.appendChild(root)
    return root
  }

  it('375 px : la ligne 2 suit le titre et l’état, sur une ligne, sans intitulé ; la cellule résumée est masquée', () => {
    injectListCss()
    setWidth(375)
    const root = sampleMeta()
    const q = (t: string) => getComputedStyle(root.querySelector<HTMLElement>(`[data-test="${t}"]`)!)
    expect(q('meta').display).toBe('block')
    expect(q('meta').order).toBe('2')
    expect(q('meta').whiteSpace).toBe('nowrap')
    expect(q('meta').textOverflow).toBe('ellipsis')
    expect(q('title').order).toBe('0')
    expect(q('state').order).toBe('1')
    expect(q('cell').display).toBe('none')
  })

  it('1 280 px : la ligne 2 est masquée (`sm:hidden` sur chaque écran), les colonnes portent les valeurs', () => {
    injectListCss()
    setWidth(1280)
    const root = sampleMeta()
    expect(getComputedStyle(root.querySelector<HTMLElement>('[data-test="cell"]')!).display).not.toBe('none')
    const app = resolve(process.cwd(), 'app')
    const metas = vueFiles(app).flatMap((file) => [...readFileSync(file, 'utf8').matchAll(/class="(rmm-list__meta[^"]*)"/g)].map((m) => [relative(app, file), m[1]!]))
    expect(metas.length).toBeGreaterThanOrEqual(5)
    expect(metas.filter(([, cls]) => !cls!.split(' ').includes('sm:hidden'))).toEqual([])
  })
})

/* Point 1 de la recette : une liste tient dans sa carte au bureau. Largeur de la carte = fenêtre − barre
   latérale (248 px) − retraits de la page (2 × 40 px), bornée par `max-w-page` (1 360 px). On additionne les
   minimums des pistes, les gouttières (`gap-4`) et les retraits (`px-5`) lus dans le gabarit. */
function cardWidth(viewport: number): number {
  return Math.min(viewport - 248 - 80, 1360)
}

function minTrackSum(template: string): { sum: number; count: number } {
  const tracks = template.split('_')
  const sum = tracks.reduce((total, track) => {
    const px = /^(\d+)px$/.exec(track) ?? /^minmax\((\d+)px,/.exec(track)
    return total + (px ? Number(px[1]) : 0)
  }, 0)
  return { sum, count: tracks.length }
}

function listWidth(template: string, gap = 16): number {
  const { sum, count } = minTrackSum(template)
  return sum + (count - 1) * gap + 2 * 20
}

describe('listes qui tiennent dans leur carte au bureau (#125, point 1)', () => {
  it('Appareils : colonne Agent masquée sous 1 360 px, la colonne État n’est plus coupée à 1 280 px', () => {
    const source = readFileSync(resolve(process.cwd(), 'app/pages/devices/index.vue'), 'utf8')
    const columns = /const columns = '([^']+)'/.exec(source)![1]!
    const narrow = /^grid-cols-\[([^\]]+)\]/.exec(columns)![1]!
    const wide = /min-\[1360px\]:grid-cols-\[([^\]]+)\]/.exec(columns)![1]!
    expect(minTrackSum(narrow).count).toBe(6)
    expect(minTrackSum(wide).count).toBe(7)
    expect(listWidth(narrow)).toBeLessThanOrEqual(cardWidth(1280))
    expect(listWidth(wide)).toBeLessThanOrEqual(cardWidth(1360))
    expect(source).toContain(`min-w-[${listWidth(narrow)}px] min-[1360px]:min-w-[${listWidth(wide)}px] rmm-list`)
    expect(source).toContain("const agentColumn = 'hidden min-[1360px]:block'")
    // En-tête, ligne et squelette masquent la même colonne.
    expect(source.match(/:class="agentColumn"/g)).toHaveLength(3)
  })

  it('Exécutions : la colonne Résultat tient dans la carte de 1 280 px', () => {
    const source = readFileSync(resolve(process.cwd(), 'app/components/ExecutionHistory.vue'), 'utf8')
    const cols = /const cols = 'grid-cols-\[([^\]]+)\]'/.exec(source)![1]!
    // Gouttières de 12 px (`gap-3`) : la colonne Résultat tient « 1 non exécuté : hors ligne » (écart O).
    expect(source.match(/grid gap-3 /g)).toHaveLength(3)
    expect(listWidth(cols, 12)).toBeLessThanOrEqual(cardWidth(1280))
    expect(cols).toContain('minmax(165px,')
    expect(source).toContain(`min-w-[${listWidth(cols, 12)}px] rmm-list`)
  })
})
