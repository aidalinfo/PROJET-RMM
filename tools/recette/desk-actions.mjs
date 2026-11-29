// Bureau distant piloté par une liste d'actions (lot 4, critères 3 et 7, presse-papiers) : ouvre ou
// rejoint la session, joue les actions dans l'ordre, journalise les messages de contrôle (bureau
// sécurisé, consentement, presse-papiers), l'arrivée de la première image, et enregistre le flux H.264.
// Usage : RMM_JWT=$(./api.sh token) node desk-actions.mjs <machine> <dossier de sortie> <action>…
// Variables : RMM_JWT (obligatoire, jamais en argument : S11), RMM_BASE_URL. Certificat : README.md.
//
// Actions :
//   wait:<s>              attendre
//   key:<code>            appui et relâche d'une touche (code `KeyboardEvent.code`, ex. Enter, ArrowLeft)
//   keys:<c1>+<c2>…       combinaison (appuis dans l'ordre, relâches dans l'ordre inverse), ex.
//                         keys:MetaLeft+KeyL (Win+L), keys:AltLeft+KeyO
//   sas                   Ctrl+Alt+Suppr (séquence sécurisée, envoyée par le service)
//   click:<x>,<y>         clic gauche aux coordonnées de l'image
//   move:<x>,<y>          déplacement du pointeur
//   wheel:<dy>            molette (unités Windows, 120 par cran ; négatif : vers le bas)
//   clip:<texte>          envoie le texte au presse-papiers du poste
//   screen:<n|all>        écran affiché
//   snap:<nom>            enregistre l'image courante (<dossier>/<nom>.png, par ffmpeg) depuis la
//                         dernière image clé ; en JPEG (agent Linux), la dernière tuile reçue à chaque
//                         position dans <dossier>/<nom>/<x>-<y>.jpg
//   keyframe              demande une image clé
// Le texte reçu du presse-papiers du poste est affiché (« presse-papiers reçu »).
import { writeFileSync, mkdirSync, rmSync } from 'node:fs'
import { execFileSync } from 'node:child_process'

const jwt = process.env.RMM_JWT
const [machine, out, ...actions] = process.argv.slice(2)
if (!jwt || !out) {
  console.error('usage : RMM_JWT=… node desk-actions.mjs <machine> <dossier de sortie> <action>…')
  process.exit(2)
}
mkdirSync(out, { recursive: true })
const origin = process.env.RMM_BASE_URL || 'https://console.rmm.localhost'
const t0 = Date.now()
const ts = () => ((Date.now() - t0) / 1000).toFixed(1)
const sleep = ms => new Promise(res => setTimeout(res, ms))

const r = await fetch(`${origin}/api/v1/machines/${machine}/desktop-sessions`, {
  method: 'POST',
  headers: { authorization: `Bearer ${jwt}`, 'content-type': 'application/json' },
  body: '{}',
})
const s = await r.json()
console.log(ts(), 'ouverture', r.status, JSON.stringify(s).replace(/"token":"[^"]*"/g, '"token":"…"').slice(0, 400))
if (!r.ok) process.exit(1)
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
let seq = 0, frames = 0, width = 0, height = 0
let gop = [] // flux depuis la dernière image clé
let tiles = new Map() // JPEG : dernière tuile reçue à chaque position
const perDesktop = {}
let desktop = 'default'

async function play() {
  for (const a of actions) {
    const [verb, ...rest] = a.split(':')
    const arg = rest.join(':')
    console.log(ts(), 'action', a)
    if (verb === 'wait') await sleep(Number(arg) * 1000)
    else if (verb === 'key') {
      ctl({ type: 'key', code: arg, down: true, input_seq: ++seq })
      await sleep(60)
      ctl({ type: 'key', code: arg, down: false, input_seq: ++seq })
    } else if (verb === 'keys') {
      const codes = arg.split('+')
      for (const c of codes) { ctl({ type: 'key', code: c, down: true, input_seq: ++seq }); await sleep(40) }
      for (const c of [...codes].reverse()) { ctl({ type: 'key', code: c, down: false, input_seq: ++seq }); await sleep(40) }
    } else if (verb === 'sas') ctl({ type: 'secure_attention' })
    else if (verb === 'click' || verb === 'move') {
      const [x, y] = arg.split(',').map(Number)
      ctl({ type: 'pointer_move', x, y, input_seq: ++seq })
      if (verb === 'click') {
        await sleep(50)
        ctl({ type: 'pointer_button', button: 'left', down: true, x, y, input_seq: ++seq })
        await sleep(60)
        ctl({ type: 'pointer_button', button: 'left', down: false, x, y, input_seq: ++seq })
      }
    } else if (verb === 'wheel') ctl({ type: 'wheel', dx: 0, dy: Number(arg), input_seq: ++seq })
    else if (verb === 'clip') ctl({ type: 'clipboard', text: arg })
    else if (verb === 'screen') ctl({ type: 'select_screen', screen: arg === 'all' ? null : Number(arg) })
    else if (verb === 'keyframe') ctl({ type: 'request_keyframe' })
    else if (verb === 'snap') snap(arg)
    else console.log('action inconnue', a)
    await sleep(150)
  }
  console.log(ts(), `fin : ${frames} images, par bureau ${JSON.stringify(perDesktop)}`)
  ws.close(1000)
  setTimeout(() => process.exit(0), 1000)
}

function snap(name) {
  if (tiles.size) {
    const dir = `${out}/${name}`
    rmSync(dir, { recursive: true, force: true })
    mkdirSync(dir, { recursive: true })
    for (const t of tiles.values()) writeFileSync(`${dir}/${t.x}-${t.y}.jpg`, t.jpeg)
    console.log(ts(), `snap : ${tiles.size} tuiles JPEG dans ${dir} (${width}x${height}, bureau ${desktop})`)
    return
  }
  if (!gop.length) { console.log(ts(), 'snap : aucune image'); return }
  const f = `${out}/${name}.h264`
  writeFileSync(f, Buffer.concat(gop))
  try {
    execFileSync('ffmpeg', ['-v', 'error', '-y', '-i', f, '-update', '1', '-frames:v', '9999', `${out}/${name}.png`])
    console.log(ts(), `snap : ${out}/${name}.png (${width}x${height}, bureau ${desktop})`)
  } catch (e) {
    console.log(ts(), 'snap : ffmpeg a échoué', e.message)
  }
}

ws.onopen = async () => {
  ws.send(JSON.stringify({ relay_protocol_version: v.relay_protocol_version, session_id: v.session_id, role: 'viewer', token: v.token }))
  console.log(ts(), 'jambe spectateur ouverte')
  await sleep(1500)
  play()
}
ws.onmessage = (e) => {
  const u = new Uint8Array(e.data)
  if (u[0] === 1) {
    const m = JSON.parse(new TextDecoder().decode(u.subarray(1)))
    if (m.type === 'stats' || m.type === 'pong') return
    if (m.type === 'desktop_changed') desktop = m.desktop
    if (m.type === 'clipboard') console.log(ts(), 'presse-papiers reçu', JSON.stringify(m.text))
    else console.log(ts(), 'contrôle', JSON.stringify(m).slice(0, 300))
    return
  }
  if (u[0] !== 0) { console.log(ts(), 'trame', u[0], new TextDecoder().decode(u.subarray(1)).slice(0, 200)); return }
  const p = u.subarray(1)
  const dv = new DataView(p.buffer, p.byteOffset, 24)
  const codec = dv.getUint8(1), key = dv.getUint8(2) & 1
  width = dv.getUint16(4, true); height = dv.getUint16(6, true)
  frames++
  // Première image reçue (et son type) : situe les annonces de contrôle par rapport à l'image clé.
  if (frames === 1) console.log(ts(), `première image : ${key ? 'clé' : 'non clé'}, ${width}x${height}, bureau ${desktop}`)
  perDesktop[desktop] = (perDesktop[desktop] || 0) + 1
  if (codec !== 1) {
    // JPEG : nombre de tuiles (u16), puis par tuile x, y (u16), …, longueur (u32 à +8), JPEG.
    const body = p.subarray(24)
    const bv = new DataView(body.buffer, body.byteOffset, body.byteLength)
    if (key) tiles = new Map()
    let at = 2
    for (let i = 0, n = bv.getUint16(0, true); i < n; i++) {
      const x = bv.getUint16(at, true), y = bv.getUint16(at + 2, true), len = bv.getUint32(at + 8, true)
      tiles.set(`${x}-${y}`, { x, y, jpeg: Buffer.from(body.subarray(at + 12, at + 12 + len)) })
      at += 12 + len
    }
    return
  }
  if (key) gop = []
  gop.push(Buffer.from(p.subarray(24)))
}
ws.onerror = e => console.log(ts(), 'erreur ws', e.message)
ws.onclose = e => console.log(ts(), 'fermé', e.code, e.reason)
