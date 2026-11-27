// Recette du transfert de fichiers (lot 6) : liste, envoi avec coupure puis reprise, récupération avec
// coupure puis reprise, vérification des empreintes, empreinte fausse refusée.
// Usage :
//   RMM_JWT=$(./api.sh token) node files.mjs <machine> ls <chemin>
//   RMM_JWT=… node files.mjs <machine> put <fichier local> <chemin distant> [--cut <octets>] [--overwrite] [--bad-sha]
//   RMM_JWT=… node files.mjs <machine> get <chemin distant> <fichier local> [--cut <octets>]
// `--cut N` coupe le WebSocket après N octets puis reprend sous le même transfer_id (reprise).
// Variables : RMM_JWT (obligatoire, jamais en argument : S11), RMM_BASE_URL (défaut
// https://console.rmm.localhost). Certificat : voir README.md (NODE_EXTRA_CA_CERTS).
import { createHash, randomUUID } from 'node:crypto'
import { open, readFile, writeFile } from 'node:fs/promises'

const jwt = process.env.RMM_JWT
const [machine, command, ...rest] = process.argv.slice(2)
const flags = new Set(rest.filter((a) => a.startsWith('--')))
const cutIndex = rest.indexOf('--cut')
const cut = cutIndex >= 0 ? Number(rest[cutIndex + 1]) : null
const args = rest.filter((a, i) => !a.startsWith('--') && !(cutIndex >= 0 && i === cutIndex + 1))
if (!jwt || !machine || !command) {
  console.error('usage : RMM_JWT=… node files.mjs <machine> ls|put|get …')
  process.exit(2)
}
const origin = process.env.RMM_BASE_URL || 'https://console.rmm.localhost'
const base = `${origin}/api/v1`
const wsOrigin = origin.replace(/^http/, 'ws')
const headers = { authorization: `Bearer ${jwt}`, 'content-type': 'application/json' }
const CHUNK = 256 * 1024

const frame = (tag, payload) => {
  const out = new Uint8Array(payload.length + 1)
  out[0] = tag
  out.set(payload, 1)
  return out
}

async function api(method, path, body) {
  const r = await fetch(`${base}${path}`, { method, headers, body: body ? JSON.stringify(body) : undefined })
  const json = await r.json().catch(() => null)
  if (!r.ok) {
    console.log(`${method} ${path} →`, r.status, json)
    process.exit(1)
  }
  return json
}

/** Une jambe de transfert : rend { kind: 'done'|'failed'|'cut'|'closed', … }. */
function leg(session, { source, sink, cutAfter }) {
  return new Promise((resolve) => {
    const v = session.viewer
    const ws = new WebSocket(`${wsOrigin}${v.path}`, [v.subprotocol, `rmm.bearer.${jwt}`])
    ws.binaryType = 'arraybuffer'
    let moved = 0
    let ended = false
    const end = (result) => {
      if (ended) return
      ended = true
      try {
        ws.close(1000)
      } catch {}
      resolve(result)
    }
    ws.onopen = () => ws.send(JSON.stringify({ relay_protocol_version: v.relay_protocol_version, session_id: v.session_id, role: 'viewer', token: v.token }))
    ws.onmessage = async (event) => {
      const bytes = new Uint8Array(event.data)
      const payload = bytes.subarray(1)
      if (bytes[0] === 0) {
        sink(payload)
        moved += payload.length
        if (cutAfter !== null && moved >= cutAfter) end({ kind: 'cut', moved })
        return
      }
      if (bytes[0] === 2) return end({ kind: 'closed', reason: new TextDecoder().decode(payload) })
      const control = JSON.parse(new TextDecoder().decode(payload))
      console.log('  agent :', JSON.stringify(control))
      if (control.type === 'ready' && source) {
        let position = control.offset
        while (!ended && position < source.length) {
          while (ws.bufferedAmount > 4 * 1024 * 1024) await new Promise((r) => setTimeout(r, 10))
          const next = Math.min(position + CHUNK, source.length)
          ws.send(frame(0, source.subarray(position, next)))
          moved += next - position
          position = next
          if (cutAfter !== null && moved >= cutAfter) {
            // Laisse partir ce qui est en file, puis coupe.
            await new Promise((r) => setTimeout(r, 500))
            return end({ kind: 'cut', moved })
          }
        }
      }
      if (control.type === 'done') end({ kind: 'done', digest: control.digest, path: control.path })
      if (control.type === 'failed') end({ kind: 'failed', error: control.error })
    }
    ws.onclose = (e) => end({ kind: 'closed', code: e.code, reason: e.reason })
  })
}

const sha = (bytes) => createHash('sha256').update(bytes).digest('hex')

if (command === 'ls') {
  const path = args[0]
  const result = await api('GET', `/machines/${machine}/files${path ? `?path=${encodeURIComponent(path)}` : ''}`)
  console.log(JSON.stringify(result, null, 2))
} else if (command === 'put') {
  const [local, remote] = args
  const data = new Uint8Array(await readFile(local))
  const digest = sha(data)
  const sent = flags.has('--bad-sha') ? digest.replace(/^./, (c) => (c === '0' ? '1' : '0')) : digest
  const transferId = randomUUID()
  console.log(`envoi de ${data.length} octets, sha256 ${digest}${sent !== digest ? ' (empreinte volontairement fausse)' : ''}`)
  let cutAfter = cut
  for (let attempt = 1; attempt <= 4; attempt++) {
    const started = Date.now()
    const session = await api('POST', `/machines/${machine}/file-transfers`, {
      direction: 'to_agent',
      path: remote,
      size: data.length,
      sha256: sent,
      overwrite: flags.has('--overwrite'),
      transfer_id: transferId,
      resume_from: attempt === 1 ? 0 : data.length,
    })
    const result = await leg(session, { source: data, sink: () => {}, cutAfter })
    console.log(`tentative ${attempt} (${((Date.now() - started) / 1000).toFixed(1)} s) :`, JSON.stringify(result))
    if (result.kind === 'done') {
      console.log(result.digest.sha256 === digest ? 'EMPREINTE OK' : 'EMPREINTE DIFFÉRENTE')
      process.exit(0)
    }
    if (result.kind === 'failed') process.exit(1)
    cutAfter = null
  }
  process.exit(1)
} else if (command === 'get') {
  const [remote, local] = args
  const transferId = randomUUID()
  const file = await open(local, 'w')
  let received = 0
  let cutAfter = cut
  for (let attempt = 1; attempt <= 4; attempt++) {
    const started = Date.now()
    const session = await api('POST', `/machines/${machine}/file-transfers`, { direction: 'from_agent', path: remote, transfer_id: transferId, resume_from: received })
    const result = await leg(session, {
      sink: (bytes) => {
        file.write(bytes, 0, bytes.length, received)
        received += bytes.length
      },
      cutAfter,
    })
    console.log(`tentative ${attempt} (${((Date.now() - started) / 1000).toFixed(1)} s, ${received} octets reçus) :`, JSON.stringify(result))
    if (result.kind === 'done') {
      await file.close()
      const local_sha = sha(await readFile(local))
      console.log(local_sha === result.digest.sha256 ? `EMPREINTE OK ${local_sha}` : `EMPREINTE DIFFÉRENTE ${local_sha}`)
      process.exit(local_sha === result.digest.sha256 ? 0 : 1)
    }
    if (result.kind === 'failed') process.exit(1)
    cutAfter = null
  }
  await file.close()
  await writeFile(`${local}.echec`, '')
  process.exit(1)
} else {
  console.error(`commande inconnue : ${command}`)
  process.exit(2)
}
