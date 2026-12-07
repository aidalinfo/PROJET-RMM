// Renouvellement de l'autorisation d'une jambe spectateur (#99) : un jeton nouveau part en texte sur
// la jambe, jamais deux fois le même, rien après la fin ; le terminal le démarre à l'ouverture.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { connectViewer, type ViewerAccess } from '../../app/utils/terminal-session'
import { RENEWAL_CHECK_MS, renewalMessage, startRenewal } from '../../app/utils/viewer-renewal'
import { bytes, FakeSocket } from './support/fake-socket'

const SESSION = '5b1e7c1a-3f0e-4c8e-9a51-6f1d2b7c9e01'
const VIEWER: ViewerAccess = {
  session_id: SESSION,
  token: 'jeton-de-jambe-usage-unique',
  expires_in_secs: 60,
  path: `/api/v1/terminal-sessions/${SESSION}/viewer`,
  subprotocol: 'rmm.relay.v1',
  relay_protocol_version: 1,
}

beforeEach(() => {
  vi.useFakeTimers()
  FakeSocket.reset()
})
afterEach(() => vi.useRealTimers())

function openSocket(): FakeSocket {
  const socket = FakeSocket.create('wss://x/viewer', [])
  socket.open()
  return socket
}

describe('renouvellement de la jambe', () => {
  it('envoie chaque jeton nouveau, une seule fois, en texte', async () => {
    const socket = openSocket()
    let current = 'jwt-1'
    const renewal = startRenewal({ socket, getToken: async () => current, initialToken: 'jwt-1' })
    await vi.advanceTimersByTimeAsync(RENEWAL_CHECK_MS)
    expect(socket.texts()).toEqual([])
    current = 'jwt-2'
    await vi.advanceTimersByTimeAsync(RENEWAL_CHECK_MS)
    await vi.advanceTimersByTimeAsync(RENEWAL_CHECK_MS)
    expect(socket.texts()).toEqual([renewalMessage('jwt-2')])
    expect(JSON.parse(socket.texts()[0] as string)).toEqual({ type: 'renew', token: 'jwt-2' })
    renewal.stop()
    current = 'jwt-3'
    await vi.advanceTimersByTimeAsync(RENEWAL_CHECK_MS * 2)
    expect(socket.texts()).toEqual([renewalMessage('jwt-2')])
  })

  it('un échec d’obtention du jeton est signalé et la vérification suivante réessaie', async () => {
    const socket = openSocket()
    const errors: unknown[] = []
    let fail = true
    startRenewal({
      socket,
      getToken: async () => {
        if (fail) throw new Error('console injoignable')
        return 'jwt-2'
      },
      initialToken: 'jwt-1',
      onError: (error) => errors.push(error),
    })
    await vi.advanceTimersByTimeAsync(RENEWAL_CHECK_MS)
    expect(errors).toHaveLength(1)
    fail = false
    await vi.advanceTimersByTimeAsync(RENEWAL_CHECK_MS)
    expect(socket.texts()).toEqual([renewalMessage('jwt-2')])
  })

  it('le terminal renouvelle sa jambe ouverte et s’arrête à la fin', async () => {
    let current = 'jwt-1'
    const ends: string[] = []
    connectViewer({
      apiBase: 'https://console.exemple.fr/api/v1',
      viewer: VIEWER,
      jwt: 'jwt-1',
      getToken: async () => current,
      size: { cols: 80, rows: 24 },
      createSocket: FakeSocket.create,
      handlers: { onData: () => {}, onEnd: (e) => ends.push(e.reason) },
    })
    const socket = FakeSocket.last()
    socket.open()
    current = 'jwt-2'
    await vi.advanceTimersByTimeAsync(RENEWAL_CHECK_MS)
    // Le hello, puis le renouvellement.
    expect(socket.texts().slice(1)).toEqual([renewalMessage('jwt-2')])
    socket.receive(bytes(2, 'autorisation du technicien retirée'))
    expect(ends).toEqual(['authRevoked'])
    current = 'jwt-3'
    await vi.advanceTimersByTimeAsync(RENEWAL_CHECK_MS * 2)
    expect(socket.texts()).toHaveLength(2)
  })
})
