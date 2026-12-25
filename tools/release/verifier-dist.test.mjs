// Tests de tools/release/verifier-dist.mjs (job `version` de .seve/workflows/checks.yml, issue #75) : les
// fichiers extraits de l'image de construction sont bien ceux que décrit manifest.json, écrit APRÈS la
// vérification cryptographique de la signature. Dispositions des quatre agents, reprises de la 0.17.20.
//
//   node --test tools/release/verifier-dist.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { checkDist as check } from './verifier-dist.mjs'

const COMMIT = 'a'.repeat(40)
const checkDist = (dir, expected) => check(dir, expected).errors
const sha = (text) => createHash('sha256').update(text).digest('hex')

function dist (t, paths, { version = '1.2.3', commit = COMMIT, extra = [] } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'rmm-dist-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const write = (path, content) => {
    mkdirSync(dirname(join(dir, path)), { recursive: true })
    writeFileSync(join(dir, path), content)
  }
  const files = paths.map((path) => {
    write(path, `contenu de ${path}`)
    return { name: path.split('/').pop(), path, size: Buffer.byteLength(`contenu de ${path}`), sha256: sha(`contenu de ${path}`) }
  })
  for (const path of extra) write(path, 'en trop')
  const save = (manifest) => writeFileSync(join(dir, 'manifest.json'), JSON.stringify(manifest))
  const manifest = { product: 'x', version, commit, files }
  save(manifest)
  return { dir, manifest, save, write }
}

const expected = { version: '1.2.3', commit: COMMIT }
const WINDOWS = ['x86_64-pc-windows-msvc/rmm-agent.exe', 'aarch64-pc-windows-msvc/rmm-agent.exe']

test('dispositions réelles acceptées : Windows, macOS, Linux, Android (.apk.idsig compris)', (t) => {
  assert.deepEqual(checkDist(dist(t, WINDOWS).dir, expected), [])
  assert.deepEqual(checkDist(dist(t, ['bin/x86_64-apple-darwin/rmm-agent', 'bin/universal-apple-darwin/rmm-agent', 'archives/rmm-agent-macos-1.2.3.tar.gz']).dir, expected), [])
  assert.deepEqual(checkDist(dist(t, ['bin/x86_64-unknown-linux-gnu/rmm-agent', 'packages/rmm-agent_1.2.3-1_amd64.deb']).dir, expected), [])
  assert.deepEqual(checkDist(dist(t, ['apk/rmm-agent-1.2.3.apk', 'aab/rmm-agent-1.2.3.aab'], { extra: ['apk/rmm-agent-1.2.3.apk.idsig'] }).dir, expected), [])
})

test('binaire remplacé après le manifeste : refusé, même de taille égale', (t) => {
  const d = dist(t, WINDOWS)
  d.write(WINDOWS[0], `Contenu de ${WINDOWS[0]}`)
  assert.match(checkDist(d.dir, expected).join('\n'), /x86_64-pc-windows-msvc\/rmm-agent\.exe : SHA-256/)
})

test('fichier absent, en trop, ou lien symbolique : refusé', (t) => {
  const missing = dist(t, WINDOWS)
  rmSync(join(missing.dir, WINDOWS[1]))
  assert.match(checkDist(missing.dir, expected).join('\n'), /aarch64-pc-windows-msvc\/rmm-agent\.exe : absent/)
  assert.match(checkDist(dist(t, WINDOWS, { extra: ['autre.exe'] }).dir, expected).join('\n'), /autre\.exe : absent du manifeste/)
  for (const path of ['packages/autre.deb', 'bin/x/rmm-agent', 'apk/b.apk', 'archives/a.tar.gz']) {
    assert.deepEqual(checkDist(dist(t, WINDOWS, { extra: [path] }).dir, expected), [`${path} : absent du manifeste`])
  }
  const link = dist(t, WINDOWS)
  rmSync(join(link.dir, WINDOWS[0]))
  symlinkSync(join(link.dir, WINDOWS[1]), join(link.dir, WINDOWS[0]))
  symlinkSync('/etc/hostname', join(link.dir, 'lien.txt'))
  assert.match(checkDist(link.dir, expected).join('\n'), /rmm-agent\.exe : lien ou fichier spécial[\s\S]*lien\.txt : absent du manifeste/)
})

test('fichier hors manifeste que rien ne publie (.idsig, textes de licence) : signalé, pas refusé', (t) => {
  const extra = ['apk/rmm-agent-1.2.3.apk.idsig', 'licences/SOURCE.txt', 'licences/LICENSE']
  const { errors, unlisted } = check(dist(t, ['apk/rmm-agent-1.2.3.apk'], { extra }).dir, expected)
  assert.deepEqual(errors, [])
  assert.deepEqual([...unlisted].sort(), [...extra].sort())
})

test('autre commit, autre version, commit inconnu, chemin suspect, manifeste illisible ou vide : refusé', (t) => {
  assert.match(checkDist(dist(t, WINDOWS, { commit: 'b'.repeat(40) }).dir, expected).join('\n'), /commit/)
  assert.match(checkDist(dist(t, WINDOWS, { commit: 'unknown' }).dir, expected).join('\n'), /commit/)
  assert.match(checkDist(dist(t, WINDOWS, { version: '1.2.4' }).dir, expected).join('\n'), /version/)
  const bad = dist(t, WINDOWS)
  bad.manifest.files[0].path = '../rmm-agent.exe'
  bad.save(bad.manifest)
  assert.match(checkDist(bad.dir, expected).join('\n'), /chemin suspect/)
  const broken = dist(t, WINDOWS)
  writeFileSync(join(broken.dir, 'manifest.json'), '{')
  assert.match(checkDist(broken.dir, expected).join('\n'), /manifest\.json illisible/)
  assert.match(checkDist(dist(t, []).dir, expected).join('\n'), /aucun fichier/)
})

test('ligne de commande : version du dépôt, code 1 en cas d\'écart, code 2 sans commit complet', (t) => {
  const script = fileURLToPath(new URL('./verifier-dist.mjs', import.meta.url))
  const version = JSON.parse(readFileSync(new URL('../../apps/console/package.json', import.meta.url), 'utf8')).version
  const run = (...args) => spawnSync(process.execPath, [script, ...args], { encoding: 'utf8' })
  const ok = dist(t, WINDOWS, { version })
  assert.equal(run(ok.dir, '--commit', COMMIT).status, 0)
  assert.equal(run(ok.dir, '--commit', 'c'.repeat(40)).status, 1)
  assert.equal(run(ok.dir, '--commit', 'abc').status, 2)
  assert.equal(run(ok.dir).status, 2)
})
