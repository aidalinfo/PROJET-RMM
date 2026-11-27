// Recette du bureau distant : ouvre une session, reçoit les images, injecte des entrées, enregistre le flux.
// Usage : RMM_JWT=$(./api.sh token) node desk.mjs <machine> <dossier de sortie> [secondes, défaut 20]
// Variables : RMM_JWT (obligatoire, jamais en argument : S11), RMM_BASE_URL (défaut
// https://console.rmm.localhost), RMM_DESK_KEY (touche injectée, défaut Space). Certificat : README.md.
//
// Déroulé : jambe spectateur, attente 6 s, ping, 5 déplacements de souris, appui/relâche de la touche,
// ping, envoi du presse-papiers « recette-lot4 », fermeture au bout de la durée. Le flux H.264 est
// écrit dans <dossier>/flux.h264 (Annex B, décodable par ffmpeg) ; en repli JPEG, les tuiles de la
// première image clé sont écrites en tuile-<i>-<x>-<y>.jpg.
import { writeFileSync, mkdirSync } from 'node:fs'

const jwt = process.env.RMM_JWT
const [machine, out, secs = '20'] = process.argv.slice(2)
if (!jwt || !out) {
  console.error('usage : RMM_JWT=… node desk.mjs <machine> <dossier de sortie> [secondes]')
  process.exit(2)
}
mkdirSync(out, { recursive: true })
const origin = process.env.RMM_BASE_URL || 'https://console.rmm.localhost'
const base = `${origin}/api/v1`
const wsOrigin = origin.replace(/^http/, 'ws')
const t0 = Date.now()
const ts = () => ((Date.now() - t0) / 1000).toFixed(2)
const sleep = ms => new Promise(res => setTimeout(res, ms))

const r = await fetch(`${base}/machines/${machine}/desktop-sessions`, {
  method: 'POST',
  headers: { authorization: `Bearer ${jwt}`, 'content-type': 'application/json' },
  body: '{}',
})
const s = await r.json()
console.log(ts(), 'ouverture', r.status, JSON.stringify(s).slice(0, 300))
if (!r.ok) process.exit(1)
const v = s.viewer
const ws = new WebSocket(`${wsOrigin}${v.path}`, [v.subprotocol, `rmm.bearer.${jwt}`])
ws.binaryType = 'arraybuffer'
// Trame de contrôle : octet 1 puis JSON.
const ctl = (o) => {
  const b = new TextEncoder().encode(JSON.stringify(o))
  const f = new Uint8Array(b.length + 1)
  f[0] = 1
  f.set(b, 1)
  ws.send(f)
}
let frames = 0, bytes = 0, keyframes = 0, savedKey = false, lastSeq = 0
const h264 = []
let seq = 0
const sent = new Map()
ws.onopen = async () => {
  ws.send(JSON.stringify({ relay_protocol_version: v.relay_protocol_version, session_id: v.session_id, role: 'viewer', token: v.token }))
  console.log(ts(), 'jambe spectateur ouverte')
  await sleep(6000)
  ctl({ type: 'ping', seq: 1 }); sent.set('ping', Date.now())
  for (let i = 0; i < 5; i++) {
    seq++; sent.set(seq, Date.now())
    ctl({ type: 'pointer_move', x: 100 + i * 40, y: 100 + i * 30, input_seq: seq })
    await sleep(700)
  }
  const k = process.env.RMM_DESK_KEY || 'Space'
  seq++; sent.set(seq, Date.now()); ctl({ type: 'key', code: k, down: true, input_seq: seq })
  seq++; sent.set(seq, Date.now()); ctl({ type: 'key', code: k, down: false, input_seq: seq })
  await sleep(3000)
  ctl({ type: 'ping', seq: 2 }); sent.set('ping', Date.now())
  ctl({ type: 'clipboard', text: 'recette-lot4' })
  setTimeout(() => {
    console.log(ts(), `fin : ${frames} images, ${keyframes} clés, ${(bytes / 1024).toFixed(0)} Kio, dernier input_seq=${lastSeq}`)
    if (h264.length) writeFileSync(`${out}/flux.h264`, Buffer.concat(h264))
    ws.close(1000)
    setTimeout(() => process.exit(0), 1500)
  }, Number(secs) * 1000)
}
ws.onmessage = (e) => {
  const u = new Uint8Array(e.data)
  if (u[0] === 1) {
    const j = new TextDecoder().decode(u.subarray(1))
    // Les statistiques arrivent souvent : on n'en affiche qu'environ une sur trois.
    if (!j.includes('"stats"') || Math.random() < 0.3) console.log(ts(), 'contrôle', j.slice(0, 300))
    if (j.includes('"pong"')) console.log(ts(), 'aller-retour', Date.now() - sent.get('ping'), 'ms')
    return
  }
  if (u[0] !== 0) { console.log(ts(), 'trame', u[0], new TextDecoder().decode(u.subarray(1)).slice(0, 200)); return }
  // Image : en-tête de 24 octets (codec, drapeau clé, largeur, hauteur, input_seq appliqué), puis la charge.
  const p = u.subarray(1)
  const dv = new DataView(p.buffer, p.byteOffset, 24)
  const codec = dv.getUint8(1), key = dv.getUint8(2) & 1, w = dv.getUint16(4, true), h = dv.getUint16(6, true), iseq = dv.getUint32(16, true)
  frames++; bytes += p.length; if (key) keyframes++
  if (iseq !== lastSeq) {
    console.log(ts(), `image avec input_seq=${iseq} (latence entrée→image ${sent.has(iseq) ? Date.now() - sent.get(iseq) : '?'} ms)`)
    lastSeq = iseq
  }
  if (frames <= 3 || key) console.log(ts(), `image ${frames} codec=${codec === 1 ? 'h264' : 'jpeg'} clé=${key} ${w}x${h} ${p.length} o`)
  const body = p.subarray(24)
  if (codec === 1) {
    h264.push(Buffer.from(body))
  } else if (!savedKey && key) {
    // Repli JPEG : nombre de tuiles (u16), puis par tuile x, y (u16), …, longueur (u32 à +8), JPEG.
    savedKey = true
    const bv = new DataView(body.buffer, body.byteOffset)
    const n = bv.getUint16(0, true)
    let at = 2
    for (let i = 0; i < n; i++) {
      const x = bv.getUint16(at, true), y = bv.getUint16(at + 2, true), len = bv.getUint32(at + 8, true)
      writeFileSync(`${out}/tuile-${i}-${x}-${y}.jpg`, body.subarray(at + 12, at + 12 + len))
      at += 12 + len
    }
    console.log(ts(), n, 'tuiles enregistrées')
  }
}
ws.onerror = e => console.log(ts(), 'erreur ws', e.message)
ws.onclose = e => console.log(ts(), 'fermé', e.code, e.reason)
