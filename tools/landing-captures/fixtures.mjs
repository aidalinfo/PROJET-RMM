// Données FICTIVES servies à la console à la place de l'API Rust, pour les captures de la landing
// (capture.mjs). Un cabinet comptable de onze postes ; noms de postes, de personnes et de fichiers
// inventés, cohérents avec les textes de la landing (apps/landing/index.html). Les formes suivent
// packages/api-client/openapi.json (champs obligatoires compris : un champ manquant vide un composant).

// Identifiants stables (UUID fictifs) : les adresses des écrans en dépendent.
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`
const GROUPS = { compta: id(101), accueil: id(102), direction: id(103), serveurs: id(104) }
const M = {
  accueil: id(201), compta1: id(202), compta2: id(203), compta3: id(204), compta4: id(205),
  direction: id(206), portable3: id(207), portable7: id(208), mac: id(209), srv: id(210), tablette: id(211),
}
const DEPLOYMENT = id(301)
const SCRIPT = id(401)
const EXECUTION = id(402)
const CAMPAIGN = id(501)
const AI_ACTION = id(601)
const AI_CLIENT = 'Claude'
const TERMINAL_SESSION = id(701)
const DESKTOP_SESSION = id(702)

/** Horodatage ISO `minutes` avant maintenant (les écrans affichent des durées relatives). */
const ago = (minutes) => new Date(Date.now() - minutes * 60_000).toISOString()
const later = (minutes) => ago(-minutes)

const WIN = { os_family: 'windows', os_name: 'Windows 11 Professionnel', os_version: '24H2', os_build: '26100.2605', arch: 'x86_64' }
const AGENT_CAPS = ['inventory', 'command', 'terminal', 'event_log', 'packages', 'windows_update', 'files', 'desktop', 'self_update', 'help_request']

function machine (key, hostname, group, extra = {}) {
  return {
    id: M[key],
    agent_id: id(900 + Object.keys(M).indexOf(key)),
    agent_version: '0.9.0',
    capabilities: AGENT_CAPS,
    domain: 'MOREL',
    enrolled_at: ago(60 * 24 * 41),
    group_id: GROUPS[group],
    hostname,
    inventory_at: ago(35),
    ip_addresses: [`192.168.10.${20 + Object.keys(M).indexOf(key)}`],
    last_seen_at: ago(0.2),
    logged_on_users: [],
    status: 'online',
    ...WIN,
    ...extra,
  }
}

const MACHINES = [
  machine('accueil', 'PC-ACCUEIL-01', 'accueil', { logged_on_users: ['MOREL\\c.roux'] }),
  machine('compta1', 'PC-COMPTA-01', 'compta', { logged_on_users: ['MOREL\\s.petit'] }),
  machine('compta2', 'PC-COMPTA-02', 'compta', { logged_on_users: ['MOREL\\n.lambert'] }),
  machine('compta3', 'PC-COMPTA-03', 'compta', { logged_on_users: ['MOREL\\j.girard'] }),
  machine('compta4', 'PC-COMPTA-04', 'compta', { status: 'offline', last_seen_at: ago(130) }),
  machine('direction', 'PC-DIRECTION', 'direction', { logged_on_users: ['MOREL\\p.morel'] }),
  machine('portable3', 'PORTABLE-03', 'direction', { os_build: '22631.4602', os_version: '23H2', os_name: 'Windows 11 Professionnel' }),
  machine('portable7', 'PORTABLE-07', 'compta', { status: 'offline', last_seen_at: ago(60 * 26) }),
  machine('mac', 'MAC-STUDIO', 'direction', { os_family: 'macos', os_name: 'macOS', os_version: '15.2', os_build: '24C101', arch: 'aarch64', domain: null }),
  machine('srv', 'srv-fichiers', 'serveurs', { os_family: 'linux', os_name: 'Debian GNU/Linux', os_version: '13', os_build: '6.12.6-amd64', domain: null, capabilities: AGENT_CAPS.filter((c) => !['windows_update', 'desktop'].includes(c)) }),
  machine('tablette', 'TABLETTE-ACCUEIL', 'accueil', { os_family: 'android', os_name: 'Android', os_version: '14', os_build: 'UP1A.231005.007', arch: 'aarch64', domain: null }),
]
const byId = new Map(MACHINES.map((m) => [m.id, m]))

const ALL_CAPABILITIES = [
  'view_machines', 'manage_machines', 'run_commands', 'open_terminal', 'read_event_logs', 'read_security_log',
  'remote_control', 'manage_packages', 'install_patches', 'transfer_files', 'manage_scripts', 'manage_enrollment',
]

const page = (items) => ({ items, next_offset: null })

function aiAction (userId) {
  return {
    id: AI_ACTION,
    client_id: AI_CLIENT,
    kind: 'execution',
    status: 'pending',
    reason: 'Événement 7034 répété depuis 08:12 dans le journal System : le spouleur d’impression s’arrête.',
    requested_by: userId,
    mine: true,
    created_at: ago(4),
    expires_at: later(26),
    machines: [{ id: M.compta2, hostname: 'PC-COMPTA-02', available: true, os_family: 'windows', status: 'online' }],
    shell: 'powershell',
    context: 'system',
    script_body: 'Restart-Service -Name Spooler',
    timeout_secs: 120,
    session_open: false,
  }
}

const PRINT_SCRIPT = [
  'Stop-Service -Name Spooler -Force',
  'Remove-Item "$env:SystemRoot\\System32\\spool\\PRINTERS\\*" -Force',
  'Start-Service -Name Spooler',
  'Get-Service Spooler | Select-Object Status',
].join('\n')

function deployment () {
  return {
    id: DEPLOYMENT,
    name: 'Mozilla Firefox, groupe Comptabilité',
    kind: 'package',
    status: 'running',
    package: { kind: 'winget', name: 'Mozilla.Firefox', version: '134.0' },
    package_version_id: id(311),
    target_group_id: GROUPS.compta,
    counts: { total: 6, succeeded: 3, running: 1, pending: 1, offline: 1, failed: 0, cancelled: 0, not_applicable: 0, succeeded_reboot_required: 0 },
    created_at: ago(48),
    created_by: 'Thomas Fontaine',
    start_at: ago(45),
    expires_at: later(60 * 24),
    max_attempts: 3,
    max_concurrency: 4,
    timeout_secs: 1800,
    update_ids: [],
  }
}

function target (key, status, extra = {}) {
  const m = byId.get(M[key])
  return {
    machine_id: m.id, hostname: m.hostname, machine_deleted: false, status, attempts: status === 'pending' ? 0 : 1,
    log_tail: '', dispatched_at: status === 'pending' ? null : ago(40), started_at: status === 'pending' ? null : ago(39),
    finished_at: status.startsWith('succeeded') ? ago(30) : null, exit_code: status.startsWith('succeeded') ? 0 : null,
    ...extra,
  }
}

function eventLogs () {
  const rec = (n, minutes, level, provider, eventId, message) => ({
    record_id: 48_210 - n, computer: 'PC-COMPTA-02.morel.local', event_id: eventId, level, log: 'System', provider,
    message, raw_xml: '<Event/>', time_created: ago(minutes),
  })
  return {
    page_size: 100,
    next_cursor: null,
    records: [
      rec(0, 3, 'error', 'Service Control Manager', 7034, 'Le service Spouleur d’impression s’est arrêté de façon inattendue. Il s’est produit 3 fois.'),
      rec(1, 3.1, 'warning', 'Microsoft-Windows-PrintService', 372, 'Échec de l’impression du document « Relevé décembre » sur Imprimante comptabilité.'),
      rec(2, 17, 'information', 'Microsoft-Windows-WindowsUpdateClient', 19, 'Installation réussie : Mise à jour de sécurité 2026-12 pour Windows 11 (KB5048667).'),
      rec(3, 44, 'warning', 'disk', 153, 'L’opération d’E/S à l’adresse logique 0x1a0e2 du disque 0 a fait l’objet d’une nouvelle tentative.'),
      rec(4, 44.3, 'information', 'Microsoft-Windows-Kernel-General', 12, 'Le système d’exploitation a démarré.'),
      rec(5, 44.4, 'information', 'EventLog', 6005, 'Le service Journal des événements a démarré.'),
      rec(6, 61, 'information', 'Microsoft-Windows-Time-Service', 35, 'Le service de temps synchronise l’heure système avec la source DC01.morel.local.'),
      rec(7, 95, 'error', 'Service Control Manager', 7034, 'Le service Spouleur d’impression s’est arrêté de façon inattendue. Il s’est produit 2 fois.'),
      rec(8, 120, 'information', 'Microsoft-Windows-Winlogon', 7001, 'Notification d’ouverture de session utilisateur pour le programme d’amélioration.'),
    ],
  }
}

function listing () {
  const dir = 'C:\\Users\\Public\\Documents'
  const e = (kind, name, size, minutes) => ({ kind, name, path: `${dir}\\${name}`, size, modified: ago(minutes) })
  return {
    result: 'listing', path: dir, parent: 'C:\\Users\\Public', skipped: 0, truncated: false,
    entries: [
      e('directory', 'Factures', null, 60 * 20),
      e('directory', 'Modèles', null, 60 * 24 * 12),
      e('file', 'pilote-imprimante.zip', 50_541_772, 90),
      e('file', 'export-compta.csv', 2_516_582, 60 * 21),
      e('file', 'notes-installation.txt', 6_144, 60 * 24 * 3),
      e('file', 'procedure-sauvegarde.pdf', 319_488, 60 * 24 * 23),
    ],
  }
}

function campaign () {
  const c = {
    id: CAMPAIGN, name: 'Agent 0.9.0', version: '0.9.0', status: 'running', batch_size: 3, failure_threshold_percent: 20,
    rollback_after_secs: 300, created_at: ago(25), created_by: 'Thomas Fontaine', deadline_at: later(60 * 24 * 2),
    counts: { total: 6, succeeded: 3, in_flight: 2, pending: 0, rolled_back: 1, failed: 0, rejected: 0, skipped: 0, unsupported: 0, cancelled: 0 },
  }
  const t = (key, status, extra = {}) => {
    const m = byId.get(M[key])
    return {
      machine_id: m.id, hostname: m.hostname, machine_deleted: false, os_family: m.os_family, arch: m.arch,
      from_version: '0.8.2', current_version: status === 'succeeded' ? '0.9.0' : '0.8.2', status,
      dispatched_at: ago(20), updated_at: ago(2), finished_at: ['succeeded', 'rolled_back'].includes(status) ? ago(8) : null, ...extra,
    }
  }
  return {
    campaign: c,
    targets: [
      t('accueil', 'succeeded'), t('compta2', 'succeeded'), t('direction', 'succeeded'),
      t('mac', 'verified'), t('srv', 'downloading'),
      t('portable3', 'rolled_back', { reason: 'La version 0.9.0 ne s’est pas reconnectée dans le délai : l’agent en place l’a arrêtée et supprimée.' }),
    ],
  }
}

function executionResults () {
  const r = (key, status, extra = {}) => {
    const m = byId.get(M[key])
    return { machine_id: m.id, hostname: m.hostname, machine_deleted: false, status, stdout: '', stderr: '', output_truncated: false, ...extra }
  }
  const done = { exit_code: 0, duration_ms: 2140, started_at: ago(1.8), finished_at: ago(1.7), stdout: '\nStatus\n------\nRunning\n' }
  return [
    r('compta1', 'completed', done),
    r('compta2', 'completed', { ...done, duration_ms: 2380 }),
    r('compta3', 'running', { started_at: ago(0.3), stdout: 'Arrêt du service Spouleur d’impression…\n' }),
    r('compta4', 'offline'),
  ]
}

/**
 * Écrans capturés : clé de ecrans.js, adresse dans la console, préparation (clics), et zones que la
 * landing anime par-dessus la capture (`rects`, sélecteurs ; relevés dans captures.json) :
 * `desktop` (bureau du poste, curseur), `cursor` (curseur du terminal, frappe), `focus` (halo).
 */
export const SCREENS = [
  {
    key: 'bureau',
    path: `/devices/${M.accueil}/desktop`,
    prepare: async (page) => { await page.click('[data-test=open-desktop]'); await page.waitForSelector('[data-test=desktop-toolbar]') },
    settle: 1500,
    rects: { desktop: '[data-test=desktop-canvas]' },
  },
  { key: 'paquets', path: `/deployments/${DEPLOYMENT}`, rects: { focus: 'row:PC-DIRECTION' } },
  {
    key: 'powershell',
    path: `/executions/${EXECUTION}`,
    prepare: async (page) => { await page.click('summary') },
    rects: { focus: 'row:PC-COMPTA-03' },
  },
  { key: 'journaux', path: `/devices/${M.compta2}/events`, waitFor: 'text=Il s’est produit 3 fois', rects: { focus: 'row:Le service Spouleur d’impression s’est arrêté de façon inattendue. Il s’est produit 3 fois.' } },
  {
    key: 'terminal',
    path: `/devices/${M.srv}/terminal`,
    prepare: async (page) => {
      await page.click('[data-context=system]')
      await page.click('[data-test=open-terminal]')
      await page.waitForSelector('[data-test=terminal-host] .xterm-rows')
    },
    settle: 1500,
    rects: { cursor: '[data-test=terminal-host] .xterm-cursor', terminal: '[data-test=terminal-host]' },
  },
  { key: 'fichiers', path: `/devices/${M.direction}/files`, waitFor: 'text=pilote-imprimante.zip', rects: { focus: 'row:pilote-imprimante.zip' } },
  { key: 'maj', path: `/agent-updates/${CAMPAIGN}`, rects: { focus: 'row:MAC-STUDIO' } },
  { key: 'ia', path: `/ai-actions/${AI_ACTION}`, waitFor: '[data-test=approve]', rects: { focus: '[data-test=approve]' } },
]

/** Sortie du terminal simulé (séquences VT), terminée par une invite vide où la landing tape. */
const PROMPT = '\x1b[32mroot@srv-fichiers\x1b[0m:\x1b[34m~\x1b[0m# '
const TERMINAL_OUTPUT = [
  `${PROMPT}systemctl is-active smbd`,
  'active',
  `${PROMPT}df -h /srv`,
  'Sys. de fichiers Taille Utilisé Dispo Uti% Monté sur',
  '/dev/sdb1          916G    611G  259G  71% /srv',
  `${PROMPT}journalctl -u smbd --since today | tail -n 2`,
  'déc. 07 08:01:12 srv-fichiers smbd[812]: daemon ready',
  'déc. 07 08:01:12 srv-fichiers systemd[1]: Started smbd.service - Samba SMB Daemon.',
  PROMPT,
].join('\r\n')

const relayFrame = (tag, payload) => Buffer.concat([Buffer.from([tag]), Buffer.from(payload)])

/** Trame vidéo `jpeg_tiles` (apps/console/app/utils/desktop-frames.ts) : une seule tuile, image clé. */
function desktopFrame ({ jpeg, width, height }) {
  const header = Buffer.alloc(24)
  header.writeUInt8(1, 0)
  header.writeUInt8(2, 1)
  header.writeUInt8(1, 2)
  header.writeUInt8(0, 3)
  header.writeUInt16LE(width, 4)
  header.writeUInt16LE(height, 6)
  const tile = Buffer.alloc(14)
  tile.writeUInt16LE(1, 0)
  tile.writeUInt16LE(0, 2)
  tile.writeUInt16LE(0, 4)
  tile.writeUInt16LE(width, 6)
  tile.writeUInt16LE(height, 8)
  tile.writeUInt32LE(jpeg.length, 10)
  return relayFrame(0, Buffer.concat([header, tile, jpeg]))
}

const viewer = (session, kind) => ({
  session_id: session, token: 'jeton-fictif', expires_in_secs: 30, path: `/relay/${kind}/${session}`,
  subprotocol: 'rmm.relay.v1', relay_protocol_version: 1, recorded: kind === 'terminal' ? true : null,
})

/** Routeur de l'API fictive : (méthode, chemin sans /api/v1, paramètres) → { status?, body } ou null. */
export function createApi ({ organizationId, userId, email, desktop }) {
  const routes = [
    ['GET', /^\/me$/, () => ({ user_id: userId, email, organization_id: organizationId, role: 'technician', capabilities: ALL_CAPABILITIES, client_ip: '82.66.93.207', instance_admin: false })],
    ['GET', /^\/features$/, () => ({ event_logs: true, files: true, packages: true, remote_control: true, scripts: true, terminal: true })],
    ['GET', /^\/ai-access$/, () => ({ enabled: true, actions_enabled: true, desktop_enabled: false })],
    ['GET', /^\/groups$/, () => page([
      { id: GROUPS.compta, name: 'Comptabilité', consent_mode: 'notify', machine_count: 5, created_at: ago(60 * 24 * 41) },
      { id: GROUPS.accueil, name: 'Accueil', consent_mode: 'prompt', machine_count: 2, created_at: ago(60 * 24 * 41) },
      { id: GROUPS.direction, name: 'Direction', consent_mode: 'prompt', machine_count: 3, created_at: ago(60 * 24 * 41) },
      { id: GROUPS.serveurs, name: 'Serveurs', consent_mode: 'none', machine_count: 1, created_at: ago(60 * 24 * 41) },
    ])],
    ['GET', /^\/machines$/, (_m, query) => {
      const items = MACHINES.filter((m) => (!query.get('group_id') || m.group_id === query.get('group_id')) && (!query.get('status') || m.status === query.get('status')))
      return { ...page(items), total: items.length }
    }],
    ['GET', /^\/machines\/([^/]+)$/, (m) => byId.get(m[1]) ?? null],
    ['GET', /^\/machines\/[^/]+\/event-logs$/, () => eventLogs()],
    ['GET', /^\/machines\/[^/]+\/files$/, () => listing()],
    ['GET', /^\/ai-actions$/, () => page([aiAction(userId)])],
    ['GET', /^\/ai-actions\/([^/]+)$/, () => aiAction(userId)],
    ['GET', /^\/deployments\/([^/]+)$/, () => deployment()],
    ['GET', /^\/deployments\/[^/]+\/targets$/, () => page([
      target('compta1', 'succeeded'), target('compta2', 'succeeded'), target('compta3', 'succeeded'),
      target('direction', 'running', { stage: 'download' }), target('portable7', 'offline'), target('compta4', 'pending'),
    ])],
    ['GET', /^\/deployments\/[^/]+\/events$/, () => page([])],
    ['GET', /^\/scripts\/([^/]+)$/, () => ({ id: SCRIPT, name: 'Vider la file d’impression', description: 'Arrête le spouleur, vide la file et le relance.', shell: 'powershell', body: PRINT_SCRIPT, created_at: ago(60 * 24 * 9), updated_at: ago(60 * 24 * 2), created_by: 'Thomas Fontaine' })],
    ['GET', /^\/executions\/([^/]+)$/, () => ({ id: EXECUTION, script_id: SCRIPT, script: PRINT_SCRIPT, shell: 'powershell', context: 'system', author: 'Thomas Fontaine', created_at: ago(2), timeout_secs: 300, max_output_bytes: 1_048_576 })],
    ['GET', /^\/executions\/[^/]+\/results$/, () => page(executionResults())],
    // Flux SSE du suivi : l'état, puis la fin (la console relit alors /results).
    ['GET', /^\/executions\/[^/]+\/events$/, () => ({
      contentType: 'text/event-stream',
      raw: `data: ${JSON.stringify({ type: 'snapshot', results: executionResults() })}\n\ndata: ${JSON.stringify({ type: 'end' })}\n\n`,
    })],
    ['POST', /^\/machines\/([^/]+)\/terminal-sessions$/, (m) => ({ status: 201, body: { session_id: TERMINAL_SESSION, machine_id: m[1], shell: 'bash', context: 'system', recorded: true, viewer: viewer(TERMINAL_SESSION, 'terminal') } })],
    ['POST', /^\/machines\/([^/]+)\/desktop-sessions$/, (m) => ({ status: 201, body: { session_id: DESKTOP_SESSION, machine_id: m[1], consent_mode: 'prompt', joined: false, view_only: false, viewer: viewer(DESKTOP_SESSION, 'desktop') } })],
    ['GET', /^\/agent-update-campaigns$/, () => page([campaign().campaign])],
    ['GET', /^\/agent-update-campaigns\/([^/]+)$/, () => campaign()],
  ]
  /** Réponse HTTP : { status?, body } (JSON), { status?, contentType, raw }, ou null sans fixture. */
  function http (method, path, query) {
    for (const [verb, pattern, handler] of routes) {
      const match = verb === method && path.match(pattern)
      if (!match) continue
      const out = handler(match, query)
      if (out === null) return { status: 404, body: { error: 'introuvable' } }
      if (out && (out.raw !== undefined || (out.status && out.body !== undefined))) return out
      return { body: out }
    }
    return null
  }

  /** Jambe spectateur simulée (relais) : répond au `RelayHello` par la sortie du terminal ou l'image. */
  function ws (path, send) {
    if (path.startsWith('/relay/terminal/')) {
      return () => send(relayFrame(0, Buffer.from(TERMINAL_OUTPUT, 'utf8')))
    }
    if (path.startsWith('/relay/desktop/') && desktop) {
      return () => {
        send(relayFrame(1, JSON.stringify({ type: 'screens', screens: [{ index: 0, name: 'Écran 1', x: 0, y: 0, width: desktop.width, height: desktop.height, primary: true }], selected: 0 })))
        send(relayFrame(1, JSON.stringify({ type: 'encoder', codec: 'jpeg_tiles', hardware: false, name: 'jpeg' })))
        send(desktopFrame(desktop))
      }
    }
    return null
  }

  return { http, ws }
}
