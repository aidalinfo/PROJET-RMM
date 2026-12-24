// Jambe spectateur du terminal, avec un faux WebSocket : sous-protocoles (jeton jamais dans l'URL),
// hello, frappes et sortie, redimensionnement, fin du processus, fin de session et erreurs.
import { readFileSync } from 'node:fs'

import { beforeEach, describe, expect, it } from 'vitest'

import {
  connectViewer,
  inviteLink,
  openErrorKey,
  displayCauseFromCloseFrame,
  reasonFromCloseFrame,
  sessionIdFromQuery,
  type TerminalEnd,
  type ViewerAccess,
  viewerSocketUrl,
} from '../../app/utils/terminal-session'
import { bytes, FakeSocket } from './support/fake-socket'

const SESSION = '5b1e7c1a-3f0e-4c8e-9a51-6f1d2b7c9e01'
const JWT = 'eyJhbGciOiJFZERTQSJ9.eyJzdWIiOiJ1MSJ9.c2ln'
const VIEWER: ViewerAccess = {
  session_id: SESSION,
  token: 'jeton-de-jambe-usage-unique',
  expires_in_secs: 60,
  path: `/api/v1/terminal-sessions/${SESSION}/viewer`,
  subprotocol: 'rmm.relay.v1',
  relay_protocol_version: 1,
}

function setup(size = { cols: 100, rows: 30 }) {
  const out: string[] = []
  const exits: (number | null)[] = []
  const ends: TerminalEnd[] = []
  let opened = 0
  const viewer = connectViewer({
    apiBase: 'https://console.exemple.fr/api/v1',
    viewer: VIEWER,
    jwt: JWT,
    size,
    createSocket: FakeSocket.create,
    handlers: {
      onOpen: () => opened++,
      onData: (b) => out.push(new TextDecoder().decode(b)),
      onExited: (code) => exits.push(code),
      onEnd: (e) => ends.push(e),
    },
  })
  return { viewer, socket: FakeSocket.last(), out, exits, ends, opened: () => opened }
}

beforeEach(() => FakeSocket.reset())

describe('ouverture de la jambe spectateur', () => {
  it('URL sans jeton, sous-protocoles du relais et du jeton Better Auth, trames binaires', () => {
    const { socket } = setup()
    expect(socket.url).toBe(`wss://console.exemple.fr/api/v1/terminal-sessions/${SESSION}/viewer`)
    expect(socket.url).not.toContain(JWT)
    expect(socket.url).not.toContain(VIEWER.token)
    expect(socket.protocols).toEqual(['rmm.relay.v1', `rmm.bearer.${JWT}`])
    expect(socket.binaryType).toBe('arraybuffer')
  })

  it('à l’ouverture : le hello en texte, puis un redimensionnement qui redessine l’invite', () => {
    const { socket, opened } = setup({ cols: 132, rows: 43 })
    expect(socket.sent).toEqual([])
    socket.open()
    expect(socket.texts().map((t) => JSON.parse(t))).toEqual([{ relay_protocol_version: 1, session_id: SESSION, role: 'viewer', token: VIEWER.token }])
    expect(socket.frames()).toEqual([[1, '{"type":"resize","cols":132,"rows":43}']])
    expect(opened()).toBe(1)
  })

  it('URL du WebSocket : origine de l’API, http → ws, préfixe de chemin conservé', () => {
    expect(viewerSocketUrl('http://localhost:8080/api/v1', '/api/v1/x/viewer')).toBe('ws://localhost:8080/api/v1/x/viewer')
    expect(viewerSocketUrl('https://rmm.exemple.fr/outil/api/v1/', '/api/v1/x/viewer')).toBe('wss://rmm.exemple.fr/outil/api/v1/x/viewer')
  })
})

describe('échanges', () => {
  it('frappes → trame 0 ; sortie (trame 0) → terminal', () => {
    const { socket, viewer, out } = setup()
    viewer.sendInput('dir\r')
    expect(socket.sent).toEqual([]) // rien avant l’ouverture
    socket.open()
    viewer.sendInput('dir\r')
    expect(socket.frames().at(-1)).toEqual([0, 'dir\r'])
    socket.receive(bytes(0, 'PS C:\\> '))
    socket.receiveText('ignoré')
    expect(out).toEqual(['PS C:\\> '])
  })

  it('redimensionnement envoyé seulement quand la taille change', () => {
    const { socket, viewer } = setup({ cols: 80, rows: 24 })
    socket.open()
    viewer.resize(80, 24)
    viewer.resize(100, 40)
    viewer.resize(100, 40)
    viewer.resize(5000, 0)
    expect(socket.frames()).toEqual([
      [1, '{"type":"resize","cols":80,"rows":24}'],
      [1, '{"type":"resize","cols":100,"rows":40}'],
      [1, '{"type":"resize","cols":1000,"rows":1}'],
    ])
  })

  it('un redimensionnement avant l’ouverture part avec l’ouverture', () => {
    const { socket, viewer } = setup({ cols: 80, rows: 24 })
    viewer.resize(90, 30)
    socket.open()
    expect(socket.frames()).toEqual([[1, '{"type":"resize","cols":90,"rows":30}']])
  })
})

describe('fin de session', () => {
  it('`exited` avec code, puis la trame de fin : fin « processus terminé »', () => {
    const { socket, exits, ends } = setup()
    socket.open()
    socket.receive(bytes(1, '{"type":"exited","exit_code":0}'))
    expect(exits).toEqual([0])
    expect(ends).toEqual([])
    socket.receive(bytes(2, 'fin côté agent : processus terminé'))
    expect(ends).toEqual([{ reason: 'exited', exitCode: 0, canRejoin: false }])
    expect(socket.closedWith).toBe(1000)
  })

  it('fin côté agent sans `exited` : processus terminé, code inconnu', () => {
    const { socket, ends } = setup()
    socket.open()
    socket.receive(bytes(2, 'fin côté agent : processus terminé'))
    expect(ends).toEqual([{ reason: 'exited', exitCode: null, canRejoin: false }])
  })

  it('refus de l’agent `no_interactive_session`', () => {
    const { socket, ends } = setup()
    socket.open()
    socket.receive(bytes(2, 'refusée par l’agent : no_interactive_session'))
    expect(ends).toEqual([{ reason: 'noInteractiveSession', exitCode: null, canRejoin: false }])
  })

  it('« Terminer la session » envoie la trame de fin (pour tous) puis ferme', () => {
    const { socket, viewer, ends } = setup()
    socket.open()
    viewer.terminate()
    expect(socket.frames().at(-1)?.[0]).toBe(2)
    expect(socket.closedWith).toBe(1000)
    expect(ends.map((e) => e.reason)).toEqual(['terminated'])
    socket.drop(1000)
    expect(ends).toHaveLength(1)
  })

  it('quitter la page ferme la jambe sans trame de fin (les autres spectateurs restent)', () => {
    const { socket, viewer, ends } = setup()
    socket.open()
    viewer.leave()
    expect(socket.frames().filter(([t]) => t === 2)).toEqual([])
    expect(socket.closedWith).toBe(1000)
    socket.drop(1000)
    expect(ends).toEqual([])
  })

  it('coupure réseau : fin « coupée », reconnexion possible', () => {
    const { socket, ends } = setup()
    socket.open()
    socket.drop(1006)
    expect(ends).toEqual([{ reason: 'disconnected', exitCode: null, canRejoin: true }])
  })

  it('poignée de main refusée (401, 403, 404 : le navigateur ne voit qu’une fermeture)', () => {
    const { socket, ends } = setup()
    socket.drop(1006)
    expect(ends.map((e) => e.reason)).toEqual(['connectFailed'])
  })

  it('jeton refusé (1008) et trame trop grande (1009)', () => {
    const a = setup()
    a.socket.open()
    a.socket.drop(1008)
    expect(a.ends.map((e) => e.reason)).toEqual(['rejected'])
    const b = setup()
    b.socket.open()
    b.socket.drop(1009)
    expect(b.ends.map((e) => e.reason)).toEqual(['tooLarge'])
  })

  it('trame illisible : fin « protocole », WebSocket fermé', () => {
    const { socket, ends } = setup()
    socket.open()
    socket.receive([7, 1])
    expect(ends.map((e) => e.reason)).toEqual(['protocol'])
    expect(socket.closedWith).toBe(1002)
  })

  it('spectateur trop lent : la session continue, reconnexion proposée', () => {
    const { socket, ends } = setup()
    socket.open()
    socket.receive(bytes(2, 'spectateur trop lent : reconnectez-vous'))
    expect(ends).toEqual([{ reason: 'slowViewer', exitCode: null, canRejoin: true }])
  })
})

describe('motifs et erreurs', () => {
  it('motifs de fin du relais', () => {
    expect(reasonFromCloseFrame('refusée par l\'agent : consent_denied')).toBe('consentDenied')
    // Agent Linux : session Wayland d'un bureau autre que GNOME ou KDE Plasma (ADR 0025), motif `wayland_session`.
    expect(reasonFromCloseFrame('refusée par l\'agent : wayland_session')).toBe('waylandSession')
    // Agent Linux : affichage X11 inaccessible à l'assistant (`display_unavailable`).
    expect(reasonFromCloseFrame('refusée par l\'agent : display_unavailable')).toBe('displayUnavailable')
    expect(reasonFromCloseFrame('refusée par l\'agent : inconnu')).toBe('refused')
    // Agent qui ne connaît pas ce canal : refus `unsupported`, ou erreur `Unsupported` (texte de l'agent).
    expect(reasonFromCloseFrame('refusée par l\'agent : unsupported')).toBe('unsupported')
    expect(reasonFromCloseFrame('erreur de l\'agent : bureau distant : non pris en charge par cet agent')).toBe('unsupported')
    expect(reasonFromCloseFrame('fermée par un spectateur')).toBe('closedByViewer')
    // Agent Windows : la console du poste passe à une autre session (#357, ADR 0006 point 7).
    expect(reasonFromCloseFrame('fin côté agent : la console du poste a changé de session')).toBe('consoleChanged')
    // Fin voulue par l'utilisateur du poste : jamais confondue avec une bascule (pas de reconnexion).
    expect(reasonFromCloseFrame('fin côté agent : fermée par l\'utilisateur du poste')).toBe('exited')
    expect(reasonFromCloseFrame("connexion de l'agent perdue")).toBe('agentLost')
    expect(reasonFromCloseFrame("l'agent n'a pas rejoint la session dans le délai")).toBe('agentAbsent')
    expect(reasonFromCloseFrame('aucun spectateur')).toBe('idle')
    expect(reasonFromCloseFrame('erreur de l\'agent : échec')).toBe('agentError')
    expect(reasonFromCloseFrame('arrêt du serveur')).toBe('serverClosed')
    // Autorisation revérifiée pendant la session, durée maximale, inactivité (#99,
    // crates/server-relay/src/authority.rs et lib.rs).
    expect(reasonFromCloseFrame('autorisation du technicien expirée')).toBe('authExpired')
    expect(reasonFromCloseFrame('autorisation du technicien retirée')).toBe('authRevoked')
    expect(reasonFromCloseFrame('durée maximale de session atteinte')).toBe('maxDuration')
    expect(reasonFromCloseFrame('session inactive : aucune saisie dans le délai')).toBe('inactive')
  })

  it('la bascule de session est reconnue par le texte exact qu’envoie l’agent Windows', () => {
    const agent = readFileSync(new URL('../../../../crates/agent-windows-host/src/platform.rs', import.meta.url), 'utf8')
    const text = /ChannelRefusal::NoInteractiveSession => "([^"]+)"/.exec(agent)?.[1]
    expect(text).toBeDefined()
    expect(reasonFromCloseFrame(`fin côté agent : ${text}`)).toBe('consoleChanged')
  })

  it('cause d’un refus display_unavailable : reconnue sous plusieurs formes, repli si inconnue, absente sinon', () => {
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable')).toBeNull()
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable (display_unreachable)')).toBe('display_unreachable')
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable : helper_exited : DISPLAY=:0')).toBe('helper_exited')
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable (helper_launch_failed)')).toBe('helper_launch_failed')
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable/unsupported_format')).toBe('unsupported_format')
    // Agent Linux sous Wayland (ADR 0025) : compositeur qui refuse, PipeWire absent, GNOME verrouillé.
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable (compositor_refused)')).toBe('compositor_refused')
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable (pipewire_unavailable)')).toBe('pipewire_unavailable')
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable (session_locked)')).toBe('session_locked')
    expect(displayCauseFromCloseFrame('refusée par l\'agent : display_unavailable (cause_de_demain)')).toBe('other')
    expect(displayCauseFromCloseFrame('refusée par l\'agent : consent_denied')).toBeNull()
    // La cause `unsupported_format` ne fait pas passer le refus pour un agent sans bureau distant.
    expect(reasonFromCloseFrame('refusée par l\'agent : display_unavailable (unsupported_format)')).toBe('displayUnavailable')
  })

  it('erreurs d’ouverture : hors ligne (409), droits (403), IP, introuvable, saturé', () => {
    expect(openErrorKey(409, 'machine_offline')).toBe('offline')
    // Même statut 409, mais machine désactivée : message distinct.
    expect(openErrorKey(409, 'machine_disabled')).toBe('disabled')
    expect(openErrorKey(409, 'machine_disabled', true)).toBe('disabled')
    // Issue #49 : une session d'agent IA ouverte n'est pas « hors ligne ».
    expect(openErrorKey(409, 'ai_session_open')).toBe('aiSessionOpen')
    expect(openErrorKey(403, 'forbidden')).toBe('forbidden')
    expect(openErrorKey(403, 'ip_not_allowed')).toBe('ipNotAllowed')
    expect(openErrorKey(404, 'not_found')).toBe('notFound')
    expect(openErrorKey(404, 'not_found', true)).toBe('sessionGone')
    expect(openErrorKey(503, 'relay_busy')).toBe('busy')
    expect(openErrorKey(400, 'invalid')).toBe('invalid')
    expect(openErrorKey(500, 'internal')).toBe('generic')
  })

  it('lien d’invitation : l’identifiant de session seulement', () => {
    const link = inviteLink('https://console.exemple.fr', 'm-1', SESSION)
    expect(link).toBe(`https://console.exemple.fr/devices/m-1/terminal?session=${SESSION}`)
    expect(link).not.toContain(VIEWER.token)
    expect(sessionIdFromQuery(SESSION.toUpperCase())).toBe(SESSION)
    expect(sessionIdFromQuery([SESSION])).toBe(SESSION)
    expect(sessionIdFromQuery('../x')).toBeNull()
    expect(sessionIdFromQuery(undefined)).toBeNull()
  })
})
