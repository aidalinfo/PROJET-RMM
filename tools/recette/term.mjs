// Recette du terminal : ouvre une session, envoie des commandes, affiche la sortie, termine par `exit 7`.
// Usage : RMM_JWT=$(./api.sh token) node term.mjs <machine> <shell> <contexte system|logged_on_user> <commande1> [<commande2> …]
// Commandes spéciales : `@resize:<colonnes>x<lignes>` envoie un redimensionnement (trame de contrôle) ;
// `@close` ferme le WebSocket sans `exit` (fermeture de l'onglet par le technicien).
// Variables : RMM_JWT (obligatoire, jamais en argument : S11), RMM_BASE_URL (défaut
// https://console.rmm.localhost). Certificat : voir README.md (NODE_EXTRA_CA_CERTS).
const jwt = process.env.RMM_JWT
const [machine, shell, context, ...cmds] = process.argv.slice(2)
if (!jwt || !context) {
  console.error('usage : RMM_JWT=… node term.mjs <machine> <shell> <contexte> <commande…>')
  process.exit(2)
}
const origin = process.env.RMM_BASE_URL || 'https://console.rmm.localhost'
const base = `${origin}/api/v1`
const wsOrigin = origin.replace(/^http/, 'ws')

const r = await fetch(`${base}/machines/${machine}/terminal-sessions`, {
  method: 'POST',
  headers: { authorization: `Bearer ${jwt}`, 'content-type': 'application/json' },
  body: JSON.stringify({ shell, context, cols: 100, rows: 30 }),
})
const s = await r.json()
if (!r.ok) { console.log('ouverture', r.status, s); process.exit(1) }
const v = s.viewer
const ws = new WebSocket(`${wsOrigin}${v.path}`, [v.subprotocol, `rmm.bearer.${jwt}`])
ws.binaryType = 'arraybuffer'
let out = ''
const dec = new TextDecoder()
// Trame : un octet de type (0 = données du terminal) puis la charge.
const frame = (t, txt) => {
  const b = new TextEncoder().encode(txt)
  const f = new Uint8Array(b.length + 1)
  f[0] = t
  f.set(b, 1)
  return f
}
const sleep = ms => new Promise(res => setTimeout(res, ms))
ws.onopen = async () => {
  ws.send(JSON.stringify({ relay_protocol_version: v.relay_protocol_version, session_id: v.session_id, role: 'viewer', token: v.token }))
  await sleep(4000)
  for (const c of cmds) {
    const m = /^@resize:(\d+)x(\d+)$/.exec(c)
    if (m) ws.send(frame(1, JSON.stringify({ type: 'resize', cols: Number(m[1]), rows: Number(m[2]) })))
    else if (c === '@close') { ws.close(1000); break }
    else ws.send(frame(0, c + '\r'))
    await sleep(2500)
  }
  if (!cmds.includes('@close')) ws.send(frame(0, 'exit 7\r'))
  setTimeout(() => { console.log(out.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, '')); process.exit(0) }, 4000)
}
ws.onmessage = (e) => {
  if (typeof e.data === 'string') { out += `\n[texte] ${e.data}\n`; return }
  const u = new Uint8Array(e.data)
  const body = dec.decode(u.subarray(1))
  out += u[0] === 0 ? body : `\n[trame ${u[0]}] ${body}\n`
}
ws.onerror = e => console.log('erreur ws', e.message)
ws.onclose = (e) => { out += `\n[fermé ${e.code} ${e.reason}]\n` }
