#!/usr/bin/env node
// Captures de recette de la console (refonte PALMI, docs/console/palmi/) : la console construite tourne avec
// sa base de développement amorcée (comptes de db:seed), Playwright s'y connecte, et chaque appel à l'API
// Rust (/api/v1) reçoit des données FICTIVES : celles de la landing (tools/landing-captures/fixtures.mjs,
// réutilisées sans les modifier) complétées ici par les écrans que la landing ne montre pas.
// Workflow : .seve/workflows/console-captures.yml ; mode d'emploi : README.md de ce dossier.
//
//   node tools/console-captures/capture.mjs --base http://127.0.0.1:3000 --out dist/captures/apres
//
// Sortie : <écran>-<largeur>-<thème>.jpg (1 280 et 390 px, clair et sombre), comme les captures des lots
// précédents, et `rapport.txt` (appels sans donnée fictive, erreurs de la page, défilement horizontal, commandes sous 44 px ou rognées).
//
// Variables : RMM_SEED_PASSWORD (mot de passe des comptes de db:seed), PLAYWRIGHT_CORE (chemin du paquet
// playwright-core installé hors du dépôt par le workflow).
import { mkdir, rm, writeFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'

import { createApi } from '../landing-captures/fixtures.mjs'

const { values } = parseArgs({
  options: {
    base: { type: 'string', default: 'http://127.0.0.1:3000' },
    out: { type: 'string', default: 'dist/captures' },
    only: { type: 'string' },
    email: { type: 'string', default: 'admin@rmm.test' },
    org: { type: 'string', default: 'cabinet-morel' },
  },
})

const password = process.env.RMM_SEED_PASSWORD
if (!password) throw new Error('RMM_SEED_PASSWORD manquante (mot de passe des comptes de db:seed)')
if (!process.env.PLAYWRIGHT_CORE) throw new Error('PLAYWRIGHT_CORE manquante (chemin de playwright-core)')
const { chromium } = await import(pathToFileURL(join(resolve(process.env.PLAYWRIGHT_CORE), 'index.mjs')).href)

const WIDTHS = [
  { width: 1280, height: 800 },
  { width: 390, height: 844 },
  // Tablette : mesure des cibles de 44 px sous 960 px (grille encore en colonnes), sans capture.
  { width: 800, height: 1000, measureOnly: true },
]
const THEMES = [
  { name: 'clair', scheme: 'light' },
  { name: 'sombre', scheme: 'dark' },
]

// Identifiants des fixtures de la landing (même calcul que fixtures.mjs).
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`
const M = { accueil: id(201), compta2: id(203), portable7: id(208), srv: id(210) }
const PACKAGE = id(1001)
const ago = (minutes) => new Date(Date.now() - minutes * 60_000).toISOString()
const later = (minutes) => ago(-minutes)

const counts = (total, succeeded, failed = 0, offline = 0) => ({ total, succeeded, failed, offline, active: 0, queued: 0, cancelled: 0 })
const EXECUTIONS = [
  { id: id(402), script: 'Get-Service Spooler | Restart-Service -Force -PassThru | Select-Object Name, Status', shell: 'powershell', context: 'system', author: 'Thomas Fontaine', created_at: ago(2), timeout_secs: 300, max_output_bytes: 1_048_576, parameters: [], results: counts(6, 5, 1) },
  { id: id(403), script: 'ipconfig /flushdns', shell: 'cmd', context: 'system', author: 'Julien Garnier', created_at: ago(60 * 3), timeout_secs: 300, max_output_bytes: 1_048_576, parameters: [], results: counts(4, 3, 0, 1) },
  { id: id(404), script: 'df -h /srv/partages', shell: 'bash', context: 'logged_on_user', author: 'Thomas Fontaine', created_at: ago(60 * 24 * 2), timeout_secs: 300, max_output_bytes: 1_048_576, parameters: [], results: counts(1, 1) },
]
const SCRIPTS = [
  { id: id(401), name: 'Vider la file d’impression', description: 'Arrête le spouleur, vide la file et le relance.', shell: 'powershell', body: 'Stop-Service Spooler', parameters: [], created_by: 'Thomas Fontaine', created_at: ago(60 * 24 * 9), updated_at: ago(60 * 24 * 2) },
  { id: id(405), name: 'Espace disque des partages', description: 'Occupation des volumes du serveur de fichiers, en Go.', shell: 'bash', body: 'df -h', parameters: [], created_by: 'Julien Garnier', created_at: ago(60 * 24 * 30), updated_at: ago(60 * 24 * 30) },
]

/** Données fictives propres à ces captures, essayées avant celles de la landing. */
function extraRoutes (base) {
  // Un poste désactivé dans la liste, pour la troisième pastille d'état.
  const disable = (m) => (m && m.id === M.portable7 ? { ...m, disabled_at: ago(60 * 24 * 3) } : m)
  const routes = [
    // Journal d'audit et enregistrements de terminal : capacité `view_audit` en plus de celles de la landing.
    ['GET', /^\/me$/, (_m, query, path) => {
      const me = base.http('GET', path, query).body
      return { ...me, capabilities: [...me.capabilities, 'view_audit'] }
    }],
    ['GET', /^\/machines$/, (_m, query, path) => {
      const out = base.http('GET', path, query)
      return { ...out.body, items: out.body.items.map(disable) }
    }],
    ['GET', /^\/machines\/([^/]+)$/, (_m, query, path) => {
      const out = base.http('GET', path, query)
      return out.status === 404 ? null : disable(out.body)
    }],
    ['GET', /^\/machines\/[^/]+\/windows-updates$/, (m, _q, path) => ({
      machine_id: path.split('/')[2],
      collected_at: ago(50),
      updates: [
        { update_id: 'a1f6c1de-0001', revision: 1, title: '2026-12 Mise à jour cumulative pour Windows 11 Version 24H2 pour systèmes x64 (KB5048667)', kb_article_ids: ['5048667'], is_downloaded: true, reboot_required: true, classification: 'Security Updates', severity: 'Critical', size_bytes: 812_000_000 },
        { update_id: 'a1f6c1de-0002', revision: 1, title: 'Mise à jour de la plateforme antimalware Microsoft Defender (KB4052623)', kb_article_ids: ['4052623'], is_downloaded: false, reboot_required: false, classification: 'Definition Updates', severity: null, size_bytes: 14_000_000 },
        { update_id: 'a1f6c1de-0003', revision: 2, title: '2026-12 Mise à jour cumulative de .NET Framework 3.5 et 4.8.1 (KB5048755)', kb_article_ids: ['5048755'], is_downloaded: false, reboot_required: true, classification: 'Updates', severity: 'Important', size_bytes: 72_000_000 },
      ],
    })],
    ['GET', /^\/maintenance-windows$/, () => ({
      items: [
        { id: id(1101), name: 'Nuit de semaine', timezone: 'Europe/Paris', days: ['monday', 'tuesday', 'wednesday', 'thursday', 'friday'], start_time: '22:00', duration_minutes: 240, created_by: 'Julien Garnier', created_at: ago(60 * 24 * 30), next_opening_at: later(300) },
        { id: id(1102), name: 'Samedi matin', timezone: 'Europe/Paris', days: ['saturday'], start_time: '08:00', duration_minutes: 180, created_by: 'Julien Garnier', created_at: ago(60 * 24 * 12), next_opening_at: later(60 * 24 * 2) },
      ],
      next_offset: null,
    })],
    ['GET', /^\/scheduled-tasks$/, () => ({
      items: [
        { id: id(1201), name: 'Vider la file d’impression chaque lundi', script_id: id(401), script_name: 'Vider la file d’impression', machine_ids: [], group_id: id(101), context: 'system', cron: '0 7 * * 1', timezone: 'Europe/Paris', catchup_minutes: 120, timeout_secs: 300, enabled: true, created_by: 'Thomas Fontaine', created_at: ago(60 * 24 * 20), updated_at: ago(60 * 24 * 2), last_run_at: ago(60 * 24 * 3), next_run_at: later(60 * 24 * 4), maintenance_window_id: null },
      ],
      next_offset: null,
    })],
    ['GET', /^\/scripts$/, () => ({ items: SCRIPTS, next_offset: null })],
    // Listes du lot 4 (#125) : de quoi remplir chaque liste au téléphone, valeurs longues comprises.
    ['GET', /^\/executions$/, () => ({ items: EXECUTIONS, next_offset: null })],
    ['GET', /^\/deployments$/, (_m, query) => {
      const first = base.http('GET', `/deployments/${id(301)}`, query).body
      return {
        items: [
          first,
          { ...first, id: id(302), name: 'Correctifs Windows de décembre, tous les postes du cabinet', kind: 'windows_updates', status: 'scheduled', package: null, package_version_id: null, update_ids: ['a1f6c1de-0001', 'a1f6c1de-0003'], start_at: later(60 * 5), created_at: ago(60 * 3), counts: { ...first.counts, total: 9, succeeded: 0, running: 0, pending: 9, offline: 0 } },
          { ...first, id: id(303), name: 'Lecteur PDF du cabinet 24.5.1', status: 'completed', package: { kind: 'msi', name: 'Lecteur PDF du cabinet', version: '24.5.1' }, finished_at: ago(60 * 26), start_at: ago(60 * 28), created_at: ago(60 * 28), counts: { ...first.counts, total: 6, succeeded: 5, running: 0, pending: 0, offline: 0, failed: 1 } },
        ],
        next_offset: null,
      }
    }],
    ['GET', /^\/packages$/, () => ({
      items: [
        { id: PACKAGE, name: 'Lecteur PDF du cabinet', description: 'Lecteur PDF déployé sur les postes de la comptabilité.', created_by: 'Julien Garnier', created_at: ago(60 * 24 * 60), retired_at: null },
        { id: id(1002), name: 'Logiciel de comptabilité (client lourd)', description: 'Client de l’éditeur, version imposée par le cabinet comptable.', created_by: 'Thomas Fontaine', created_at: ago(60 * 24 * 90), retired_at: null },
        { id: id(1003), name: 'Mozilla.Firefox', description: 'Navigateur par winget.', created_by: 'Thomas Fontaine', created_at: ago(60 * 24 * 120), retired_at: null },
      ],
      next_offset: null,
    })],
    ['GET', /^\/audit$/, () => ({
      items: [
        { id: 9003, action: 'terminal.open', actor_id: 'Thomas Fontaine', actor_kind: 'user', details: {}, occurred_at: ago(12), outcome: 'success', source_ip: '82.66.93.207', target_id: M.srv, target_kind: 'machine' },
        { id: 9002, action: 'deployment.create', actor_id: 'Julien Garnier', actor_kind: 'user', details: {}, occurred_at: ago(48), outcome: 'success', source_ip: '2a01:e0a:1f3:7c50:9d21:4b8e:12aa:3f07', target_id: id(301), target_kind: 'deployment' },
        { id: 9001, action: 'auth.login', actor_id: 'Thomas Fontaine', actor_kind: 'user', details: {}, occurred_at: ago(60 * 3), outcome: 'denied', source_ip: '82.66.93.207', target_id: null, target_kind: null },
      ],
      next_offset: null,
    })],
    ['GET', /^\/enrollment-tokens$/, () => ({
      items: [
        { id: id(1301), label: 'Postes de la comptabilité (nouvel arrivant)', group_id: id(101), created_by: 'Julien Garnier', created_at: ago(60 * 24), expires_at: later(60 * 24 * 6), max_uses: 5, use_count: 2, state: 'active', revoked_at: null },
        { id: id(1302), label: 'Serveur', group_id: id(104), created_by: 'Julien Garnier', created_at: ago(60 * 24 * 40), expires_at: ago(60 * 24 * 33), max_uses: 1, use_count: 1, state: 'exhausted', revoked_at: null },
      ],
      next_offset: null,
    })],
    ['GET', /^\/software$/, () => ({
      items: [
        { machine_id: M.compta2, hostname: 'PC-COMPTA-02', name: 'Mozilla Firefox (x64 fr)', version: '134.0' },
        { machine_id: M.accueil, hostname: 'PC-ACCUEIL', name: 'Mozilla Firefox (x64 fr)', version: '133.0.3' },
      ],
      next_offset: null,
    })],
    ['GET', /^\/agent-releases$/, () => ({
      items: [
        { id: id(1501), version: '0.9.0', os_family: 'windows', arch: 'x86_64', kind: 'binary', file_name: 'rmm-agent-0.9.0-windows-x86_64.exe', notes: '', published_at: ago(60 * 24 * 5), retired_at: null, sha256: 'ab'.repeat(32), size_bytes: 9_400_000 },
        { id: id(1502), version: '0.9.0', os_family: 'linux', arch: 'x86_64', kind: 'deb', file_name: 'rmm-agent_0.9.0_amd64.deb', notes: '', published_at: ago(60 * 24 * 5), retired_at: null, sha256: 'cd'.repeat(32), size_bytes: 7_100_000 },
      ],
      next_offset: null,
    })],
    ['GET', /^\/terminal-recordings$/, () => ({
      items: [
        { id: id(1401), machine_id: M.srv, machine_name: 'SRV-FICHIERS', opened_by: 'Thomas Fontaine', opened_at: ago(12), closed_at: ago(4), shell: 'powershell', context: 'system', cols: 120, rows: 32, bytes_in: 1_820, bytes_out: 96_400, truncated: false },
        { id: id(1402), machine_id: M.compta2, machine_name: 'PC-COMPTA-02', opened_by: 'Julien Garnier', opened_at: ago(60 * 26), closed_at: ago(60 * 25), shell: 'cmd', context: 'logged_on_user', cols: 120, rows: 32, bytes_in: 420, bytes_out: 12_800, truncated: false },
      ],
      next_offset: null,
    })],
    ['GET', /^\/packages\/([^/]+)$/, () => ({
      package: { id: PACKAGE, name: 'Lecteur PDF du cabinet', description: 'Lecteur PDF déployé sur les postes de la comptabilité.', created_by: 'Julien Garnier', created_at: ago(60 * 24 * 60), retired_at: null },
      versions: ['24.5.1', '24.4.0'].map((version, i) => ({
        id: id(1011 + i), package_id: PACKAGE, version, kind: 'msi', install_args: ['/qn'], success_exit_codes: [], timeout_secs: 900, ready: true,
        created_by: 'Julien Garnier', created_at: ago(60 * 24 * (10 + 30 * i)), file_name: `lecteur-pdf-${version}.msi`, size_bytes: 96_000_000 + i * 1_000_000,
        sha256: 'c0ffee'.padEnd(64, '0'), uploaded_at: ago(60 * 24 * (10 + 30 * i)), retired_at: null, winget_id: null, winget_source: null, winget_version: null,
      })),
    })],
  ]
  return {
    http (method, path, query) {
      for (const [verb, pattern, handler] of routes) {
        const match = verb === method && path.match(pattern)
        if (!match) continue
        const out = handler(match, query, path)
        return out === null ? { status: 404, body: { error: 'introuvable' } } : { body: out }
      }
      return base.http(method, path, query)
    },
    ws: base.ws,
  }
}

/** Ouvre le menu « ⋯ » de la première ligne et pointe l'entrée de suppression. */
async function openRowMenu (page, test) {
  await page.click('main [data-test=more-actions]')
  const item = page.locator(`[data-test=${test}], [role=menuitem]:has-text("Supprimer")`).first()
  await item.waitFor({ timeout: 10_000 })
  await item.hover().catch(() => {})
}

// Écrans touchés par les lots 3 (#129, #131, #166) et 4 (#125). `auth: false` : capturé déconnecté.
const SCREENS = [
  { key: 'connexion', path: '/login', auth: false, waitFor: 'input[type=email]' },
  { key: 'appareils', path: '/devices', waitFor: 'text=PORTABLE-07' },
  { key: 'appareil', path: `/devices/${M.compta2}`, waitFor: 'text=PC-COMPTA-02' },
  { key: 'correctifs', path: `/devices/${M.compta2}/updates`, waitFor: 'text=KB5048667' },
  {
    key: 'terminal',
    path: `/devices/${M.srv}/terminal`,
    prepare: async (page) => {
      await page.click('[data-context=system]')
      await page.click('[data-test=open-terminal]')
      await page.waitForSelector('[data-test=terminal-host] .xterm-rows')
    },
    settle: 1500,
  },
  {
    key: 'bureau',
    path: `/devices/${M.accueil}/desktop`,
    prepare: async (page) => { await page.click('[data-test=open-desktop]'); await page.waitForSelector('[data-test=desktop-toolbar]') },
    settle: 1500,
  },
  // Image entièrement noire (#409) : le bandeau apparaît après 2 s sans image visible.
  {
    key: 'bureau-noir',
    path: `/devices/${M.accueil}/desktop`,
    blackImage: true,
    prepare: async (page) => { await page.click('[data-test=open-desktop]'); await page.waitForSelector('[data-test=black-screen]') },
    settle: 500,
  },
  { key: 'maintenance-menu', path: '/maintenance-windows', waitFor: 'text=Nuit de semaine', prepare: (page) => openRowMenu(page, 'delete-window') },
  { key: 'taches-planifiees-menu', path: '/scheduled-tasks', waitFor: 'text=Vider la file d’impression chaque lundi', prepare: (page) => openRowMenu(page, 'delete-task') },
  {
    key: 'paquet-retrait',
    path: `/packages/${PACKAGE}`,
    waitFor: '[data-test=retire-version]',
    prepare: async (page) => { await page.locator('[data-test=retire-version]').first().click(); await page.waitForSelector('[role=dialog]') },
  },
  { key: 'organisation', path: '/settings/organization', waitFor: 'text=Données et propriété' },
  // Lot 4 (#125, #166 § 6) : toutes les listes au téléphone.
  { key: 'executions', path: '/executions', waitFor: 'text=ipconfig /flushdns' },
  { key: 'scripts', path: '/scripts', waitFor: 'text=Espace disque des partages' },
  { key: 'deploiements', path: '/deployments', waitFor: 'text=Correctifs Windows de décembre' },
  { key: 'deploiement', path: `/deployments/${id(301)}`, waitFor: 'text=PC-COMPTA-02' },
  { key: 'paquets', path: '/packages', waitFor: 'text=Logiciel de comptabilité' },
  { key: 'taches-planifiees', path: '/scheduled-tasks', waitFor: 'text=Vider la file d’impression chaque lundi' },
  { key: 'maintenance', path: '/maintenance-windows', waitFor: 'text=Nuit de semaine' },
  { key: 'mises-a-jour-agent', path: '/agent-updates', waitFor: 'text=Agent 0.9.0' },
  { key: 'audit', path: '/audit', waitFor: '[data-test=audit-row]' },
  { key: 'utilisateurs', path: '/users', waitFor: 'main >> text=admin@rmm.test' },
  { key: 'enrolement', path: '/devices/enrollment', waitFor: 'text=Postes de la comptabilité' },
  { key: 'logiciels', path: '/devices/software?name=Firefox', waitFor: 'text=PC-COMPTA-02' },
  { key: 'enregistrements', path: '/terminal-recordings', waitFor: 'text=SRV-FICHIERS' },
  { key: 'actions-ia', path: '/ai-actions', waitFor: 'text=Actions des agents IA' },
  { key: 'terminal-ouverture', path: `/devices/${M.srv}/terminal`, waitFor: '[data-test=terminal-setup]' },
  // Menus « ⋯ » des barres de session : déclencheur affiché sous 640 px seulement.
  {
    key: 'terminal-menu',
    path: `/devices/${M.srv}/terminal`,
    widths: [390],
    prepare: async (page) => {
      await page.click('[data-context=system]')
      await page.click('[data-test=open-terminal]')
      await page.waitForSelector('[data-test=terminal-host] .xterm-rows')
      await page.click('[data-test=terminal-more]')
      await page.waitForSelector('[data-test=terminal-more-sheet]')
    },
    settle: 1200,
  },
  {
    key: 'bureau-menu',
    path: `/devices/${M.accueil}/desktop`,
    widths: [390],
    prepare: async (page) => {
      await page.click('[data-test=open-desktop]')
      await page.waitForSelector('[data-test=desktop-toolbar]')
      await page.click('[data-test=desktop-more]')
      await page.waitForSelector('[data-test=desktop-more-sheet]')
    },
    settle: 1200,
  },
]

/**
 * Commandes de la page (fenêtre comprise ou non) relevées au doigt (#166 § 6) : moins de 44 px, ou rognées
 * par la fenêtre ou par un parent qui masque son débordement (barre trop large coupée sans défilement).
 */
function controlIssues () {
  const issues = []
  // Premier parent qui borne la commande : défilant (`scroll`, elle reste atteignable) ou masquant (`clip`).
  const bound = (el) => {
    for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
      const o = getComputedStyle(p)
      if (/(auto|scroll)/.test(o.overflowX)) return { kind: 'scroll' }
      if (/(hidden|clip)/.test(o.overflowX)) return { kind: 'clip', box: p.getBoundingClientRect() }
    }
    return { kind: 'page' }
  }
  for (const el of document.querySelectorAll('button, [role=button], [role=menuitem], select, a.rmm-btn, [role=switch]')) {
    const box0 = el.getBoundingClientRect()
    if (!box0.width || !box0.height) continue
    // Zone d'appui agrandie par un `::before` en position absolue (case à cocher : 18 px dessinés, 44 au doigt).
    const before = getComputedStyle(el, '::before')
    const grow = (v) => (before.content !== 'none' && before.position === 'absolute' && v.endsWith('px') ? Math.max(0, -parseFloat(v)) : 0)
    const r = {
      left: box0.left, right: box0.right,
      width: box0.width + grow(before.left) + grow(before.right),
      height: box0.height + grow(before.top) + grow(before.bottom),
    }
    const style = getComputedStyle(el)
    if (style.visibility === 'hidden' || el.closest('[aria-hidden=true], .xterm, .sr-only')) continue
    const name = el.getAttribute('data-test') || el.getAttribute('aria-label') || el.getAttribute('title') || el.textContent.trim().slice(0, 30)
    const label = `${el.tagName.toLowerCase()} « ${name} » ${Math.round(r.width)}×${Math.round(r.height)}`
    if (r.width < 43.5 || r.height < 43.5) issues.push(`cible sous 44 px : ${label}`)
    const b = bound(el)
    const edge = b.kind === 'clip' ? b.box : { left: 0, right: window.innerWidth }
    if (b.kind !== 'scroll' && (r.right > edge.right + 1 || r.left < edge.left - 1)) issues.push(`commande rognée : ${label}`)
  }
  return issues
}

const only = values.only ? new Set(values.only.split(',')) : null
const screens = SCREENS.filter((s) => !only || only.has(s.key))
const out = resolve(values.out)
await mkdir(out, { recursive: true })
const report = []
const log = (line) => { console.log(line); report.push(line) }

const browser = await chromium.launch({ args: ['--lang=fr-FR'], env: { ...process.env, LANG: 'fr_FR.UTF-8', LANGUAGE: 'fr' } })

// Connexion une fois avec un compte de db:seed, organisation active ; la session est reprise par chaque contexte.
const login = await browser.newContext({ locale: 'fr-FR' })
const lp = await login.newPage()
await lp.goto(`${values.base}/login`)
await lp.fill('input[type=email]', values.email)
await lp.fill('input[type=password]', password)
await lp.click('button[type=submit]')
await lp.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout: 30_000 })
const org = await lp.evaluate(async (slug) => {
  const res = await fetch('/api/auth/organization/set-active', {
    method: 'POST', credentials: 'include', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ organizationSlug: slug }),
  })
  if (!res.ok) throw new Error(`set-active : ${res.status}`)
  return res.json()
}, values.org)
const user = await lp.evaluate(async () => (await (await fetch('/api/auth/get-session', { credentials: 'include' })).json()).user)
const storageState = await login.storageState()
await login.close()
log(`connecté : ${user.email}, organisation ${org.name}`)

// Image du poste distant pour la vue de bureau : un bureau fictif dessiné ici (fond, barre des tâches,
// deux fenêtres), en JPEG, envoyé par la jambe spectateur simulée du relais.
const desktop = await (async () => {
  const size = { width: 1766, height: 1000 }
  const draw = await browser.newPage()
  await draw.setContent('<canvas></canvas>')
  const dataUrl = await draw.evaluate(([width, height]) => {
    const canvas = document.querySelector('canvas')
    canvas.width = width
    canvas.height = height
    const ctx = canvas.getContext('2d')
    const bg = ctx.createLinearGradient(0, 0, width, height)
    bg.addColorStop(0, '#1d3b5c')
    bg.addColorStop(1, '#4a6f8f')
    ctx.fillStyle = bg
    ctx.fillRect(0, 0, width, height)
    const win = (x, y, w, h, title) => {
      ctx.fillStyle = '#f3f3f3'
      ctx.fillRect(x, y, w, h)
      ctx.fillStyle = '#dfe3e8'
      ctx.fillRect(x, y, w, 36)
      ctx.fillStyle = '#1f1f1f'
      ctx.font = '18px sans-serif'
      ctx.fillText(title, x + 14, y + 24)
      ctx.fillStyle = '#c9ced6'
      for (let i = 0; i < 8; i++) ctx.fillRect(x + 20, y + 60 + i * 34, w * (0.5 + ((i * 37) % 40) / 100), 14)
    }
    win(180, 120, 760, 480, 'Explorateur de fichiers')
    win(820, 300, 700, 420, 'Bloc-notes')
    ctx.fillStyle = '#202020'
    ctx.fillRect(0, height - 56, width, 56)
    ctx.fillStyle = '#ffffff'
    ctx.font = '18px sans-serif'
    ctx.fillText('10:42', width - 80, height - 22)
    return canvas.toDataURL('image/jpeg', 0.9)
  }, [size.width, size.height])
  // La même taille, toute noire : ce que rend un poste dont la capture ne voit rien.
  const blackUrl = await draw.evaluate(() => {
    const canvas = document.querySelector('canvas')
    const ctx = canvas.getContext('2d')
    ctx.fillStyle = '#000000'
    ctx.fillRect(0, 0, canvas.width, canvas.height)
    return canvas.toDataURL('image/jpeg', 0.9)
  })
  await draw.close()
  const jpeg = (url) => ({ ...size, jpeg: Buffer.from(url.split(',')[1], 'base64') })
  return { ...jpeg(dataUrl), black: jpeg(blackUrl) }
})()

const fakeApi = (image) => extraRoutes(createApi({ organizationId: org.id, userId: user.id, email: user.email, desktop: image }))
const api = fakeApi(desktop)
const blackApi = fakeApi(desktop.black)

async function newContext ({ viewport, theme, auth, blackImage }) {
  const context = await browser.newContext({
    viewport,
    deviceScaleFactor: 1,
    colorScheme: theme.scheme,
    locale: 'fr-FR',
    timezoneId: 'Europe/Paris',
    storageState: auth ? storageState : undefined,
  })
  await context.addInitScript((mode) => { try { localStorage.setItem('rmm-color-mode', mode) } catch {} }, theme.scheme)
  const missing = new Set()
  await context.route('**/api/v1/**', async (route) => {
    const request = route.request()
    const url = new URL(request.url())
    const path = url.pathname.replace(/^\/api\/v1/, '')
    const answer = api.http(request.method(), path, url.searchParams)
    if (!answer) {
      missing.add(`${request.method()} ${path}${url.search}`)
      await route.fulfill({ status: 404, contentType: 'application/json', body: JSON.stringify({ error: 'fixture absente' }) })
      return
    }
    if (answer.raw !== undefined) await route.fulfill({ status: answer.status ?? 200, contentType: answer.contentType, body: answer.raw })
    else await route.fulfill({ status: answer.status ?? 200, contentType: 'application/json', body: JSON.stringify(answer.body) })
  })
  await context.routeWebSocket(/\/relay\//, (ws) => {
    const reply = (blackImage ? blackApi : api).ws(new URL(ws.url()).pathname, (data) => ws.send(data))
    if (!reply) { missing.add(`WS ${new URL(ws.url()).pathname}`); ws.close(); return }
    let greeted = false
    ws.onMessage(() => { if (!greeted) { greeted = true; reply() } })
  })
  return { context, missing }
}

/**
 * Un écran, une largeur, un thème. Rend faux si Better Auth a limité le débit (429 sur la session, 100
 * requêtes par 10 s et par chemin, server/lib/auth.ts) : l'écran, capture comprise, est alors repris une
 * fois, après la fenêtre.
 */
async function shoot (viewport, theme, screen, last) {
  const name = `${screen.key}-${viewport.width}-${theme.name}`
  const { context, missing } = await newContext({ viewport, theme, auth: screen.auth !== false, blackImage: screen.blackImage })
  const page = await context.newPage()
  const errors = []
  page.on('console', (msg) => { if (msg.type() === 'error') errors.push(`[console] ${msg.text()}`) })
  page.on('pageerror', (err) => errors.push(`[page] ${err.message}`))
  page.on('response', (res) => { if (res.status() >= 400 && !res.url().includes('/api/v1/')) errors.push(`[http ${res.status()}] ${res.url()}`) })
  const lines = []
  try {
    await page.goto(`${values.base}${screen.path}`)
    await page.evaluate(() => document.fonts.ready)
    if (screen.waitFor) await page.waitForSelector(screen.waitFor, { timeout: 20_000 })
    // Session perdue (429 de Better Auth) : la garde renvoie à la connexion, qui a aussi son `main h1`.
    if (screen.auth !== false && new URL(page.url()).pathname.startsWith('/login')) throw new Error('renvoyé à la connexion')
    if (screen.prepare) await screen.prepare(page)
    await page.waitForTimeout(screen.settle ?? 800)
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
    if (!viewport.measureOnly) await writeFile(join(out, `${name}.jpg`), await page.screenshot({ type: 'jpeg', quality: 82 }))
    lines.push(`${name} : ok${overflow > 0 ? `, défilement horizontal de ${overflow} px` : ''}`)
    // Cibles au doigt : relevées une fois par écran et par largeur sous 960 px, en clair.
    if (viewport.width < 960 && theme.scheme === 'light') {
      for (const issue of await page.evaluate(controlIssues)) lines.push(`  ${issue}`)
    }
  } catch (err) {
    lines.push(`${name} : ÉCHEC ${err.message.split('\n')[0]}`)
    await writeFile(join(out, `${name}.echec.jpg`), await page.screenshot({ type: 'jpeg', quality: 70 })).catch(() => {})
  }
  await context.close()
  // Un 429 sans échec visible laisse quand même un écran incomplet (rôle ou données non chargés).
  const throttled = errors.some((e) => e.startsWith('[http 429]'))
  if (throttled && !last) return false
  for (const line of lines) log(line)
  for (const m of missing) log(`  sans fixture : ${m}`)
  for (const e of errors) log(`  ${e}`)
  return true
}

for (const viewport of WIDTHS) {
  for (const theme of THEMES) {
    if (viewport.measureOnly && theme.scheme !== 'light') continue
    for (const screen of screens) {
      if (screen.widths && !screen.widths.includes(viewport.width)) continue
      if (await shoot(viewport, theme, screen, false)) continue
      await new Promise((done) => setTimeout(done, 11_000))
      await rm(join(out, `${screen.key}-${viewport.width}-${theme.name}.echec.jpg`), { force: true })
      await shoot(viewport, theme, screen, true)
    }
  }
}
await writeFile(join(out, 'rapport.txt'), `${report.join('\n')}\n`)
await browser.close()
console.log(`captures : ${out}`)
