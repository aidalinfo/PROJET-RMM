// Mesures du bureau distant (lot 4, critères 1 et 4) : aller-retour, latence entrée → image, cadence,
// débit et CPU de la capture annoncés par l'agent, pendant une durée donnée.
// Usage : RMM_JWT=$(./api.sh token) node desk-mesure.mjs <machine> [secondes, défaut 120]
// Variables : RMM_JWT (obligatoire, jamais en argument : S11), RMM_BASE_URL (défaut
// https://console.rmm.localhost), RMM_DESK_MOVE_HZ (déplacements de souris par seconde, défaut 20 ;
// 0 = aucun, spectateur passif), RMM_DESK_SCREEN (écran à afficher : index, ou `all` pour tous les écrans
// assemblés ; défaut : celui de l'agent). Certificat : README.md.
//
// Ouvre (ou rejoint) la session de bureau de la machine, puis pendant la durée :
// - un `ping` par seconde : aller-retour navigateur → agent → navigateur (« Aller-retour » de la console) ;
// - des `pointer_move` en cercle : pour chaque entrée, temps jusqu'à la première image dont l'en-tête
//   porte un numéro d'entrée appliquée ≥ le sien (méthode A de lot4-bureau-distant.md, sans le décodage
//   ni l'affichage : à lancer avec un contenu qui change à l'écran, sinon l'agent n'envoie pas d'image) ;
// - les `stats` de l'agent (img/s, kbit/s, CPU du processus de capture en ‰) ;
// - images et octets reçus.
// Affiche une ligne toutes les 10 s, puis la synthèse (médiane, p95, max).
const jwt = process.env.RMM_JWT
const [machine, secs = '120'] = process.argv.slice(2)
if (!jwt || !machine) {
  console.error('usage : RMM_JWT=… node desk-mesure.mjs <machine> [secondes]')
  process.exit(2)
}
const origin = process.env.RMM_BASE_URL || 'https://console.rmm.localhost'
const hz = Number(process.env.RMM_DESK_MOVE_HZ ?? 20)
const t0 = Date.now()
const ts = () => ((Date.now() - t0) / 1000).toFixed(1)
const sleep = ms => new Promise(res => setTimeout(res, ms))

const r = await fetch(`${origin}/api/v1/machines/${machine}/desktop-sessions`, {
  method: 'POST',
  headers: { authorization: `Bearer ${jwt}`, 'content-type': 'application/json' },
  body: '{}',
})
const s = await r.json()
console.log(ts(), 'ouverture', r.status, `session=${s.session_id ?? s.id ?? '?'} joined=${s.joined}`)
if (!r.ok) {
  console.log(JSON.stringify(s))
  process.exit(1)
}
const v = s.viewer
const ws = new WebSocket(`${origin.replace(/^http/, 'ws')}${v.path}`, [v.subprotocol, `rmm.bearer.${jwt}`])
ws.binaryType = 'arraybuffer'
const ctl = (o) => {
  const b = new TextEncoder().encode(JSON.stringify(o))
  const f = new Uint8Array(b.length + 1)
  f[0] = 1
  f.set(b, 1)
  ws.send(f)
}

const rtt = [], lat = [], stats = []
const pendingInputs = [] // [seq, instant d'envoi], croissants
const pings = new Map()
let frames = 0, bytes = 0, firstFrameAt = 0, width = 0, height = 0, encoder = '', desktop = ''
let win = { frames: 0, bytes: 0, lat: [], rtt: [] }
let running = true

ws.onopen = async () => {
  ws.send(JSON.stringify({ relay_protocol_version: v.relay_protocol_version, session_id: v.session_id, role: 'viewer', token: v.token }))
  console.log(ts(), 'jambe spectateur ouverte')
  const scr = process.env.RMM_DESK_SCREEN
  if (scr) {
    await sleep(1000)
    ctl({ type: 'select_screen', screen: scr === 'all' ? null : Number(scr) })
    console.log(ts(), 'écran demandé', scr)
  }
  await sleep(3000)
  const end = Date.now() + Number(secs) * 1000
  let seq = 0, pseq = 0, lastPing = 0, report = Date.now() + 10000, a = 0
  const step = hz > 0 ? 1000 / hz : 200
  while (Date.now() < end && running) {
    const now = Date.now()
    if (now - lastPing >= 1000) {
      pseq++
      pings.set(pseq, now)
      ctl({ type: 'ping', seq: pseq })
      lastPing = now
    }
    if (hz > 0 && width) {
      a += 0.15
      seq++
      const x = Math.round(width / 2 + Math.cos(a) * width / 4)
      const y = Math.round(height / 2 + Math.sin(a) * height / 4)
      pendingInputs.push([seq, Date.now()])
      ctl({ type: 'pointer_move', x, y, input_seq: seq })
    }
    if (now >= report) {
      const st = stats.at(-1)
      console.log(ts(), `${win.frames / 10} img/s reçues, ${((win.bytes * 8) / 10 / 1000).toFixed(0)} kbit/s reçus,`,
        `latence méd. ${med(win.lat)} ms, aller-retour méd. ${med(win.rtt)} ms`,
        st ? `| agent : ${st.fps} img/s, ${st.kbps} kbit/s, CPU capture ${(st.cpu_permille / 10).toFixed(1)} %` : '')
      win = { frames: 0, bytes: 0, lat: [], rtt: [] }
      report += 10000
    }
    await sleep(step)
  }
  running = false
  summary()
  ws.close(1000)
  setTimeout(() => process.exit(0), 1500)
}

function med(a) { return pct(a, 50) }
function pct(a, p) {
  if (!a.length) return '-'
  const b = [...a].sort((x, y) => x - y)
  return b[Math.min(b.length - 1, Math.floor((p / 100) * b.length))]
}
function summary() {
  const dur = (Date.now() - firstFrameAt) / 1000
  const cpu = stats.map(s => s.cpu_permille / 10)
  const afps = stats.map(s => s.fps), akbps = stats.map(s => s.kbps)
  const avg = a => (a.length ? (a.reduce((x, y) => x + y, 0) / a.length).toFixed(1) : '-')
  console.log('--- synthèse')
  console.log(`écran ${width}x${height}, encodeur ${encoder}, bureau ${desktop || 'default'}`)
  console.log(`images reçues ${frames} en ${dur.toFixed(0)} s (${(frames / dur).toFixed(1)} img/s), ${((bytes * 8) / dur / 1000).toFixed(0)} kbit/s reçus`)
  console.log(`aller-retour (ping) : n=${rtt.length}, médiane ${med(rtt)} ms, p95 ${pct(rtt, 95)} ms, max ${pct(rtt, 100)} ms`)
  console.log(`latence entrée → image : n=${lat.length}, médiane ${med(lat)} ms, p95 ${pct(lat, 95)} ms, max ${pct(lat, 100)} ms`)
  console.log(`agent : ${stats.length} relevés, img/s moy. ${avg(afps)} (max ${pct(afps, 100)}), kbit/s moy. ${avg(akbps)} (max ${pct(akbps, 100)}),`,
    `CPU capture moy. ${avg(cpu)} % (méd. ${med(cpu)}, max ${pct(cpu, 100)})`)
}

ws.onmessage = (e) => {
  const u = new Uint8Array(e.data)
  if (u[0] === 1) {
    const m = JSON.parse(new TextDecoder().decode(u.subarray(1)))
    if (m.type === 'pong' && pings.has(m.seq)) {
      const d = Date.now() - pings.get(m.seq)
      rtt.push(d); win.rtt.push(d); pings.delete(m.seq)
    } else if (m.type === 'stats') {
      stats.push(m)
    } else if (m.type === 'encoder') {
      encoder = `${m.codec} ${m.hardware ? 'matériel' : 'logiciel'} (${m.name})`
      console.log(ts(), 'encodeur', encoder)
    } else if (m.type === 'desktop_changed') {
      desktop = m.desktop
      console.log(ts(), 'bureau', m.desktop)
    } else {
      console.log(ts(), 'contrôle', JSON.stringify(m).slice(0, 200))
    }
    return
  }
  if (u[0] !== 0) return
  const p = u.subarray(1)
  const dv = new DataView(p.buffer, p.byteOffset, 24)
  width = dv.getUint16(4, true)
  height = dv.getUint16(6, true)
  const applied = dv.getUint32(16, true)
  const now = Date.now()
  if (!firstFrameAt) {
    firstFrameAt = now
    console.log(ts(), `première image ${width}x${height}`)
  }
  frames++; bytes += p.length; win.frames++; win.bytes += p.length
  while (pendingInputs.length && pendingInputs[0][0] <= applied) {
    // Chaque entrée compte jusqu'à la première image qui la contient (comme la console).
    const [, at] = pendingInputs.shift()
    lat.push(now - at); win.lat.push(now - at)
  }
}
ws.onerror = e => console.log(ts(), 'erreur ws', e.message)
ws.onclose = e => { console.log(ts(), 'fermé', e.code, e.reason); if (running) { running = false; summary(); process.exit(1) } }
