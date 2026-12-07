// Essai de fumée de l'image de la landing (cible `smoke` du Dockerfile), lancé DANS l'image finale :
// le point d'entrée démarre et sert la page, un script et une image avec leur type ; les fichiers du
// paquet qui ne sont pas publics (serveur, README, tests) ne sont pas servis.
import { spawn } from 'node:child_process'

const server = spawn(process.execPath, ['/app/serve.mjs'], {
  env: { ...process.env, PORT: '3999' },
  stdio: 'inherit',
})
const fail = (message) => {
  console.error(`ÉCHEC : ${message}`)
  server.kill('SIGTERM')
  process.exit(1)
}
const base = 'http://127.0.0.1:3999'
let page = null
for (let attempt = 0; attempt < 40 && !page; attempt += 1) {
  await new Promise((done) => setTimeout(done, 250))
  try {
    page = await fetch(`${base}/`)
  } catch {
    // pas encore à l'écoute
  }
}
if (!page) fail('la landing ne répond pas')
const body = await page.text()
if (page.status !== 200 || !body.includes("var PRODUCT_NAME = 'Pulse RMM'")) fail(`page d'accueil : ${page.status}`)
if (page.headers.get('cache-control') !== 'public, max-age=300') fail(`cache : ${page.headers.get('cache-control')}`)
// Issue #103 : politique de contenu posée, three.js servi par l'image elle-même.
if (!/script-src 'self' 'sha256-/.test(page.headers.get('content-security-policy') ?? '')) fail(`CSP : ${page.headers.get('content-security-policy')}`)
const expected = { '/vendor/three/build/three.module.min.js': 'text/javascript', '/vendor/three/examples/jsm/postprocessing/UnrealBloomPass.js': 'text/javascript', '/scene.js': 'text/javascript', '/ecrans.js': 'text/javascript', '/stills/ouverture.webp': 'image/webp', '/symbole-bleu.svg': 'image/svg+xml', '/captures/bureau.webp': 'image/webp', '/captures/captures.js': 'text/javascript' }
for (const [path, type] of Object.entries(expected)) {
  const response = await fetch(base + path)
  await response.arrayBuffer()
  if (response.status !== 200 || !response.headers.get('content-type').startsWith(type)) fail(`${path} : ${response.status}`)
}
for (const path of ['/serve.mjs', '/README.md', '/package.json', '/tests/landing.test.mjs']) {
  const response = await fetch(base + path)
  await response.text()
  if (response.status !== 404) fail(`${path} servi (${response.status})`)
}
server.kill('SIGTERM')
console.log('image de la landing : fumée OK')
