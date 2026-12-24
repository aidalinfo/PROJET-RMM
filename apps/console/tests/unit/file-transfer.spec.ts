// Transfert de fichiers côté console (lot 6) avec un faux client et un faux WebSocket : envoi avec
// empreinte calculée avant, reprise après coupure sous le même identifiant, récupération reprise au
// décalage reçu et vérifiée, abandon, traduction des erreurs.
import { createHash } from 'node:crypto'

import { beforeEach, describe, expect, it } from 'vitest'

import {
  agentErrorKey,
  downloadFile,
  encodeAbort,
  filesErrorKey,
  formatSize,
  joinPath,
  parseFilesControl,
  pathCrumbs,
  pathShape,
  type TransferDeps,
  uploadFile,
  validName,
} from '../../app/utils/file-transfer'
import { FakeSocket } from './support/fake-socket'

const MACHINE = '0b6f2a52-6a0e-4c43-9a83-1f1a4d0c0002'
const SESSION = '5b1e7c1a-3f0e-4c8e-9a51-6f1d2b7c9e01'
const JWT = 'eyJhbGciOiJFZERTQSJ9.eyJzdWIiOiJ1MSJ9.c2ln'

const encoder = new TextEncoder()
const control = (value: unknown) => [1, ...encoder.encode(JSON.stringify(value))]
const data = (bytes: Uint8Array) => [0, ...bytes]
const hex = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')

interface Posted {
  body: Record<string, unknown>
}

function fakeDeps(respond: (body: Record<string, unknown>) => { status: number; code?: string } | null = () => null) {
  const posted: Posted[] = []
  const client = {
    POST: async (_path: string, options: { body: Record<string, unknown> }) => {
      posted.push({ body: options.body })
      const failure = respond(options.body)
      if (failure) return { error: { code: failure.code ?? 'x', message: 'x' }, response: new Response(null, { status: failure.status }) }
      return {
        data: {
          transfer_id: options.body.transfer_id,
          session_id: SESSION,
          machine_id: MACHINE,
          direction: options.body.direction,
          path: options.body.path,
          max_bytes: 1 << 30,
          viewer: { session_id: SESSION, token: `jeton-${posted.length}`, expires_in_secs: 60, path: `/api/v1/file-transfers/${SESSION}/viewer`, subprotocol: 'rmm.relay.v1', relay_protocol_version: 1 },
        },
        response: new Response(null, { status: 201 }),
      }
    },
  }
  const deps: TransferDeps = {
    client: client as unknown as TransferDeps['client'],
    apiBase: 'https://console.exemple.fr/api/v1',
    getToken: async () => JWT,
    createSocket: FakeSocket.create,
    sleep: async () => {},
    newTransferId: () => 'b7b0a4c2-9f5e-4d0a-8a7e-0d4e6f2b1c33',
  }
  return { deps, posted }
}

async function nextSocket(count: number): Promise<FakeSocket> {
  const start = Date.now()
  while (FakeSocket.instances.length < count) {
    if (Date.now() - start > 2000) throw new Error('WebSocket attendu')
    await new Promise((r) => setTimeout(r, 1))
  }
  return FakeSocket.instances[count - 1] as FakeSocket
}

async function settle() {
  for (let i = 0; i < 20; i++) await new Promise((r) => setTimeout(r, 0))
}

/** Attend une condition (envoi par morceaux asynchrones : le nombre de tours dépend de la charge). */
async function until(condition: () => boolean, what: string) {
  const start = Date.now()
  while (!condition()) {
    if (Date.now() - start > 2000) throw new Error(`attente dépassée : ${what}`)
    await new Promise((r) => setTimeout(r, 1))
  }
}

/** Nombre d'octets de données envoyés sur une jambe. */
const sentLength = (socket: FakeSocket) => socket.sent.reduce((n, s) => (typeof s !== 'string' && s[0] === 0 ? n + s.length - 1 : n), 0)

/**
 * Contenus de centaines de Ko comparés par taille et empreinte : `toEqual` sur un `Uint8Array` compare
 * élément par élément (et un échec formate un diff de chaque octet), ce qui coûtait des secondes sur un
 * runner chargé et faisait dépasser le délai de 5 s du test.
 */
const same = (actual: Uint8Array, expected: Uint8Array) => {
  expect(actual.length).toBe(expected.length)
  expect(hex(actual)).toBe(hex(expected))
}

/** Octets de données envoyés sur une jambe (trames 0). */
function sentData(socket: FakeSocket): Uint8Array {
  const parts = socket.sent.filter((s): s is Uint8Array => typeof s !== 'string' && s[0] === 0).map((s) => s.subarray(1))
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0))
  let offset = 0
  for (const p of parts) {
    out.set(p, offset)
    offset += p.length
  }
  return out
}

const content = (length: number) => Uint8Array.from({ length }, (_, i) => (i * 131) % 253)

beforeEach(() => FakeSocket.reset())

describe('contrôles et utilitaires', () => {
  it('lit les contrôles de l’agent, ignore le reste', () => {
    expect(parseFilesControl(encoder.encode('{"type":"ready","offset":3,"size":9}'))).toEqual({ type: 'ready', offset: 3, size: 9 })
    expect(parseFilesControl(encoder.encode('{"type":"done","path":"/a","digest":{"size":1,"sha256":"ab"}}'))).toEqual({ type: 'done', path: '/a', digest: { size: 1, sha256: 'ab' } })
    expect(parseFilesControl(encoder.encode('{"type":"failed","error":{"code":"redirected","message":"m","canonical":"/b"}}'))).toEqual({
      type: 'failed',
      error: { code: 'redirected', message: 'm', canonical: '/b' },
    })
    expect(parseFilesControl(encoder.encode('{"type":"abort"}'))).toBeNull()
    expect(parseFilesControl(encoder.encode('{'))).toBeNull()
    expect(Array.from(encodeAbort())).toEqual(control({ type: 'abort' }))
  })

  it('traduit les erreurs de l’API et de l’agent', () => {
    expect(filesErrorKey(409, 'machine_offline')).toBe('offline')
    expect(filesErrorKey(409, 'machine_disabled')).toBe('disabled')
    expect(filesErrorKey(400, 'invalid_path')).toBe('invalid_path')
    expect(filesErrorKey(413, 'too_large')).toBe('too_large')
    expect(filesErrorKey(403, 'forbidden')).toBe('forbidden')
    expect(filesErrorKey(404, 'not_found')).toBe('machine_not_found')
    expect(filesErrorKey(503, 'relay_busy')).toBe('relay_busy')
    expect(filesErrorKey(500, 'internal')).toBe('generic')
    expect(agentErrorKey('not_empty')).toBe('not_empty')
    expect(agentErrorKey('code_de_demain')).toBe('other')
  })

  it('tailles, chemins et noms', () => {
    const units = ['o', 'Ko', 'Mo', 'Go', 'To']
    expect(formatSize(512, units)).toBe('512 o')
    expect(formatSize(1536, units)).toBe('1.5 Ko')
    expect(formatSize(500 * 1024 ** 2, units)).toBe('500 Mo')
    expect(formatSize(null, units)).toBe('—')
    expect(joinPath('C:\\', 'a.txt', true)).toBe('C:\\a.txt')
    expect(joinPath('C:\\Temp', 'a.txt', true)).toBe('C:\\Temp\\a.txt')
    expect(joinPath('/', 'tmp', false)).toBe('/tmp')
    expect(joinPath('/tmp', 'a', false)).toBe('/tmp/a')
    // Séparateur de la forme du chemin, même si le poste annonce l'autre système (écart L).
    expect(joinPath('C:\\Temp', 'a.txt', false)).toBe('C:\\Temp\\a.txt')
    expect(joinPath('/srv', 'a', true)).toBe('/srv/a')
    expect(validName('rapport final.pdf', true)).toBe(true)
    expect(validName('a:b', true)).toBe(false)
    expect(validName('a.', true)).toBe(false)
    expect(validName('..', false)).toBe(false)
    expect(validName('a/b', false)).toBe(false)
    expect(validName(' a', false)).toBe(false)
  })
})

describe('envoi vers le poste', () => {
  it('empreinte calculée avant, jeton en sous-protocole, octets à partir du décalage, fin vérifiée', async () => {
    const { deps, posted } = fakeDeps()
    const bytes = content(700_000)
    const progress: string[] = []
    const result = uploadFile(deps, {
      machineId: MACHINE,
      path: 'C:\\Temp\\a.bin',
      file: new Blob([bytes]),
      overwrite: true,
      onProgress: (p) => progress.push(p.phase),
    })
    const socket = await nextSocket(1)
    expect(posted[0]?.body).toEqual({ direction: 'to_agent', path: 'C:\\Temp\\a.bin', size: 700_000, sha256: hex(bytes), overwrite: true, transfer_id: 'b7b0a4c2-9f5e-4d0a-8a7e-0d4e6f2b1c33', resume_from: 0 })
    expect(socket.url).toBe(`wss://console.exemple.fr/api/v1/file-transfers/${SESSION}/viewer`)
    expect(socket.protocols).toEqual(['rmm.relay.v1', `rmm.bearer.${JWT}`])
    socket.open()
    expect(JSON.parse(socket.texts()[0] as string)).toMatchObject({ role: 'viewer', token: 'jeton-1' })
    socket.receive(control({ type: 'ready', offset: 0, size: 700_000 }))
    await until(() => sentLength(socket) >= 700_000, 'fichier entier envoyé')
    same(sentData(socket), bytes)
    socket.receive(control({ type: 'done', path: 'C:\\Temp\\a.bin', digest: { size: 700_000, sha256: hex(bytes) } }))
    expect(await result).toEqual({ ok: true, path: 'C:\\Temp\\a.bin', sha256: hex(bytes) })
    expect(progress).toContain('hashing')
    expect(progress).toContain('transferring')
  })

  it('coupure : reprise sous le même identifiant, l’agent annonce ce qu’il a gardé', async () => {
    const { deps, posted } = fakeDeps()
    const bytes = content(600_000)
    const result = uploadFile(deps, { machineId: MACHINE, path: '/tmp/a.bin', file: new Blob([bytes]), overwrite: false })
    const first = await nextSocket(1)
    first.open()
    first.receive(control({ type: 'ready', offset: 0, size: 600_000 }))
    await settle()
    first.drop(1006)
    const second = await nextSocket(2)
    expect(posted[1]?.body).toMatchObject({ transfer_id: posted[0]?.body.transfer_id, resume_from: 600_000, sha256: hex(bytes) })
    second.open()
    second.receive(control({ type: 'ready', offset: 262_144, size: 600_000 }))
    await until(() => sentLength(second) >= 600_000 - 262_144, 'reste du fichier envoyé')
    same(sentData(second), bytes.subarray(262_144))
    second.receive(control({ type: 'failed', error: { code: 'integrity', message: 'x' } }))
    expect(await result).toEqual({ ok: false, key: 'integrity', canonical: null })
  })

  it('refus de l’API traduit ; abandon envoyé à l’agent', async () => {
    const offline = fakeDeps(() => ({ status: 409, code: 'machine_offline' }))
    expect(await uploadFile(offline.deps, { machineId: MACHINE, path: '/tmp/a', file: new Blob([content(10)]), overwrite: false })).toEqual({ ok: false, key: 'offline', canonical: null })

    const { deps } = fakeDeps()
    const controller = new AbortController()
    const result = uploadFile(deps, { machineId: MACHINE, path: '/tmp/a', file: new Blob([content(10)]), overwrite: false, signal: controller.signal })
    const socket = await nextSocket(1)
    socket.open()
    controller.abort()
    expect(await result).toEqual({ ok: false, key: 'cancelled', canonical: null })
    expect(socket.frames()).toEqual([[1, '{"type":"abort"}']])
  })
})

describe('récupération depuis le poste', () => {
  it('coupure, reprise au décalage reçu, empreinte du fichier entier vérifiée', async () => {
    const { deps, posted } = fakeDeps()
    const bytes = content(500_000)
    const result = downloadFile(deps, { machineId: MACHINE, path: '/var/log/syslog' })
    const first = await nextSocket(1)
    expect(posted[0]?.body).toMatchObject({ direction: 'from_agent', path: '/var/log/syslog', resume_from: 0 })
    first.open()
    first.receive(control({ type: 'ready', offset: 0, size: 500_000 }))
    first.receive(data(bytes.subarray(0, 200_000)))
    first.drop(1006)
    const second = await nextSocket(2)
    expect(posted[1]?.body).toMatchObject({ transfer_id: posted[0]?.body.transfer_id, resume_from: 200_000 })
    second.open()
    second.receive(control({ type: 'ready', offset: 200_000, size: 500_000 }))
    second.receive(data(bytes.subarray(200_000)))
    second.receive(control({ type: 'done', path: '/var/log/syslog', digest: { size: 500_000, sha256: hex(bytes) } }))
    const done = await result
    expect(done.ok).toBe(true)
    if (done.ok) same(new Uint8Array(await done.blob.arrayBuffer()), bytes)
  })

  it('empreinte différente : refusée', async () => {
    const { deps } = fakeDeps()
    const result = downloadFile(deps, { machineId: MACHINE, path: '/a' })
    const socket = await nextSocket(1)
    socket.open()
    socket.receive(control({ type: 'ready', offset: 0, size: 3 }))
    socket.receive(data(Uint8Array.from([1, 2, 3])))
    socket.receive(control({ type: 'done', path: '/a', digest: { size: 3, sha256: '00'.repeat(32) } }))
    expect(await result).toEqual({ ok: false, key: 'integrity', canonical: null })
  })

  it('refus de l’agent traduit, avec le chemin canonique', async () => {
    const { deps } = fakeDeps()
    const result = downloadFile(deps, { machineId: MACHINE, path: '/tmp/a' })
    const socket = await nextSocket(1)
    socket.open()
    socket.receive(control({ type: 'failed', error: { code: 'redirected', message: 'lien', canonical: '/private/tmp/a' } }))
    expect(await result).toEqual({ ok: false, key: 'redirected', canonical: '/private/tmp/a' })
  })
})

describe('fin par l’utilisateur du poste (#288)', () => {
  const failed = control({ type: 'failed', error: { code: 'cancelled_by_user', message: 'x' } })

  it.each([
    ['envoi', (deps: TransferDeps) => uploadFile(deps, { machineId: MACHINE, path: '/tmp/a', file: new Blob([content(10)]), overwrite: false })],
    ['récupération', (deps: TransferDeps) => downloadFile(deps, { machineId: MACHINE, path: '/tmp/a' })],
  ])('%s : motif propre, aucune reprise', async (_name, run) => {
    const { deps, posted } = fakeDeps()
    const result = run(deps)
    const socket = await nextSocket(1)
    socket.open()
    socket.receive(control({ type: 'ready', offset: 0, size: 10 }))
    socket.receive(failed)
    socket.drop(1000)
    expect(await result).toEqual({ ok: false, key: 'cancelled_by_user', canonical: null })
    await settle()
    expect(posted).toHaveLength(1)
    expect(FakeSocket.instances).toHaveLength(1)
  })
})

describe('fil d’Ariane de l’explorateur (recette du 9/12, écart L)', () => {
  const crumbs = (path: string) => pathCrumbs(path).map((c) => [c.label, c.path])

  it('reconnaît la forme du chemin', () => {
    expect(pathShape('C:\\')).toBe('drive')
    expect(pathShape('c:/Users')).toBe('drive')
    expect(pathShape('\\\\srv\\partage')).toBe('unc')
    expect(pathShape('/var/log')).toBe('posix')
    expect(pathShape('relatif')).toBe('other')
  })

  it('découpe un chemin Windows par lecteur et dossiers, quel que soit le système du poste', () => {
    expect(crumbs('C:\\')).toEqual([['C:', 'C:\\']])
    expect(crumbs('C:\\Users\\Public\\Documents')).toEqual([
      ['C:', 'C:\\'],
      ['Users', 'C:\\Users'],
      ['Public', 'C:\\Users\\Public'],
      ['Documents', 'C:\\Users\\Public\\Documents'],
    ])
    expect(crumbs('D:\\a\\')).toEqual([['D:', 'D:\\'], ['a', 'D:\\a']])
  })

  it('garde un partage UNC comme racine', () => {
    expect(crumbs('\\\\srv\\partage\\compta')).toEqual([
      ['\\\\srv\\partage', '\\\\srv\\partage\\'],
      ['compta', '\\\\srv\\partage\\compta'],
    ])
  })

  it('découpe un chemin POSIX depuis « / »', () => {
    expect(crumbs('/')).toEqual([['/', '/']])
    expect(crumbs('/var/log')).toEqual([['/', '/'], ['var', '/var'], ['log', '/var/log']])
  })
})
