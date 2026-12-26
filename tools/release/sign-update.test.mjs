// Tests de tools/release/sign-update.mjs et de la garde de publication (job `version` de
// .seve/workflows/checks.yml). Toutes les clés sont jetables, créées à la volée dans un dossier temporaire.
//
//   node --test tools/release/sign-update.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { plan } from './publish-agents.mjs'
import { checkDist } from './verifier-dist.mjs'
import { KEY_ENV, ROOT, checkRelease, keygen, loadPrivateKey, loadUpdateKeys, parseUpdateKeys, signDist, updateMessage, verifyDist, verifyUpdate } from './sign-update.mjs'

const SCRIPT = join(ROOT, 'tools/release/sign-update.mjs')
const sha = (text) => createHash('sha256').update(text).digest('hex')

function scratch (t) {
  const dir = mkdtempSync(join(tmpdir(), 'rmm-sign-update-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

function throwaway (dir, name) {
  const file = join(dir, `${name}.key`)
  const line = keygen({ out: file, name })
  return { file, line, privateKey: loadPrivateKey({ keyFile: file }) }
}

const FILES = {
  windows: [
    { name: 'rmm-agent.exe', path: 'x86_64-pc-windows-msvc/rmm-agent.exe', target: 'x86_64-pc-windows-msvc' },
    { name: 'rmm-agent.exe', path: 'aarch64-pc-windows-msvc/rmm-agent.exe', target: 'aarch64-pc-windows-msvc' },
  ],
  linux: [
    { name: 'rmm-agent', path: 'bin/x86_64-unknown-linux-gnu/rmm-agent', kind: 'binary', arch: 'x86_64' },
    { name: 'a.deb', path: 'packages/a.deb', kind: 'deb', arch: 'x86_64' },
  ],
  macos: [
    { name: 'rmm-agent', path: 'bin/aarch64-apple-darwin/rmm-agent', kind: 'binary', arch: 'aarch64' },
    { name: 'rmm-agent', path: 'bin/universal-apple-darwin/rmm-agent', kind: 'binary', arch: 'universal' },
  ],
}

function dist (dir, os, version = '0.18.0') {
  const root = join(dir, os)
  const files = FILES[os].map((entry) => {
    const content = `${os} ${entry.path}`
    mkdirSync(dirname(join(root, entry.path)), { recursive: true })
    writeFileSync(join(root, entry.path), content)
    return { ...entry, size: content.length, sha256: sha(content), signed: false }
  })
  writeFileSync(join(root, 'manifest.json'), JSON.stringify({ product: 'rmm-agent', version, signed: false, files }))
  return root
}

const manifestOf = (root) => JSON.parse(readFileSync(join(root, 'manifest.json'), 'utf8'))

// Même texte dans crates/agent/src/update/signature.rs : les deux formats ne divergent pas.
test('le message signé est celui de référence', () => {
  assert.equal(updateMessage({ version: '0.18.0', target: 'linux/x86_64', size: 12345, sha256: 'ab'.repeat(32) }),
    `palmi-agent-update-v1\nversion=0.18.0\nos=linux\narch=x86_64\nsize=12345\nsha256=${'ab'.repeat(32)}\n`)
  for (const bad of [{ version: '1\n2' }, { target: 'android/aarch64' }, { size: 0 }, { sha256: 'AB'.repeat(32) }]) {
    assert.throws(() => updateMessage({ version: '0.18.0', target: 'linux/x86_64', size: 1, sha256: 'ab'.repeat(32), ...bad }), /non signable/)
  }
})

test('signature puis publication : les trois systèmes, clé courante ou clé de secours', async (t) => {
  const dir = scratch(t)
  const [current, spare] = [throwaway(dir, 'courante'), throwaway(dir, 'secours')]
  const keys = parseUpdateKeys(`# note\n${current.line}\n${spare.line}\n`)
  const counts = { windows: 2, linux: 1, macos: 2 }
  const sources = {}
  for (const [os, key] of [['windows', current], ['linux', spare], ['macos', current]]) {
    const root = dist(dir, os)
    assert.equal((await signDist({ os, dist: root, privateKey: key.privateKey, keys })).count, counts[os])
    assert.ok(verifyDist({ os, dist: root, keys }) > 0)
    sources[os] = { dir: root, manifest: manifestOf(root) }
  }
  assert.deepEqual(Object.keys(sources.macos.manifest.files[1].update_signatures), ['macos/x86_64', 'macos/aarch64'])
  assert.equal(sources.macos.manifest.files[0].update_signatures, undefined)
  const { items } = plan(sources, { updateKeys: keys })
  assert.equal(items.length, 6)
  for (const item of items) {
    const entry = sources[item.os_family].manifest.files.find((f) => f.sha256 === item.sha256)
    assert.equal(item.update_signature, item.kind === 'binary' ? entry.update_signatures[`${item.os_family}/${item.arch}`] : undefined)
  }
})

test('publication : binaire refusé sans signature valable', async (t) => {
  const dir = scratch(t)
  const key = throwaway(dir, 'courante')
  const keys = parseUpdateKeys(key.line)
  const root = dist(dir, 'linux')
  const source = () => ({ linux: { dir: root, manifest: manifestOf(root) } })
  assert.throws(() => plan(source(), { updateKeys: keys }), /signature de mise à jour absente/)
  await signDist({ os: 'linux', dist: root, privateKey: key.privateKey, keys })
  assert.equal(plan(source(), { updateKeys: keys }).items.length, 2)

  const altered = (change) => {
    const sources = source()
    change(sources.linux.manifest)
    return () => plan(sources, { updateKeys: keys })
  }
  const target = 'linux/x86_64'
  // Fausse, autre version, autre fichier, autre cible.
  assert.throws(altered((m) => { m.files[0].update_signatures[target] = `v1:${'00'.repeat(64)}` }), /non valable/)
  assert.throws(altered((m) => { m.version = '0.18.1' }), /non valable/)
  assert.throws(altered((m) => { m.files[0].sha256 = sha('autre') }), /non valable/)
  assert.throws(altered((m) => {
    m.files[0].arch = 'aarch64'
    m.files[0].update_signatures = { 'linux/aarch64': m.files[0].update_signatures[target] }
  }), /non valable/)
  // Autre clé, puis aucune clé publique.
  assert.throws(() => plan(source(), { updateKeys: parseUpdateKeys(throwaway(dir, 'autre').line) }), /non valable/)
  assert.throws(() => plan(source(), { updateKeys: [] }), /update-keys\.txt est vide/)
})

test('signature : clé inconnue des agents ou fichier différent du manifeste, rien n’est écrit', async (t) => {
  const dir = scratch(t)
  const [key, other] = [throwaway(dir, 'courante'), throwaway(dir, 'autre')]
  const keys = parseUpdateKeys(key.line)
  const root = dist(dir, 'linux')
  const before = readFileSync(join(root, 'manifest.json'), 'utf8')
  await assert.rejects(signDist({ os: 'linux', dist: root, privateKey: other.privateKey, keys }), /n'est pas dans/)
  writeFileSync(join(root, FILES.linux[0].path), 'autre contenu')
  await assert.rejects(signDist({ os: 'linux', dist: root, privateKey: key.privateKey, keys }), /différent du manifeste/)
  assert.equal(readFileSync(join(root, 'manifest.json'), 'utf8'), before)
})

test('keygen : fichier neuf en 0600, clé privée jamais affichée', (t) => {
  const file = join(scratch(t), 'neuve.key')
  const run = () => spawnSync(process.execPath, [SCRIPT, 'keygen', '--out', file, '--name', 'courante'], { encoding: 'utf8' })
  const first = run()
  assert.equal(first.status, 0, first.stderr)
  assert.equal(statSync(file).mode & 0o777, 0o600)
  const secret = readFileSync(file, 'utf8').trim()
  // Graine Ed25519 : 32 derniers octets du PKCS#8.
  const seed = Buffer.from(secret, 'base64').subarray(-32)
  for (const form of [secret, seed.toString('hex'), seed.toString('base64'), seed.toString('base64url')]) {
    assert.ok(!(first.stdout + first.stderr).includes(form))
  }
  const line = first.stdout.split('\n').find((l) => l.startsWith('courante '))
  const fields = { version: '1.0.0', target: 'linux/x86_64', size: 1, sha256: sha('x') }
  assert.equal(parseUpdateKeys(line).length, 1)
  assert.equal(verifyUpdate(parseUpdateKeys(line), fields, undefined), null)
  const second = run()
  assert.equal(second.status, 1)
  assert.match(second.stderr, /existe déjà/)
  assert.equal(readFileSync(file, 'utf8').trim(), secret)
})

test('clé privée : fichier trop ouvert ou contenu illisible refusés sans citer la valeur', (t) => {
  const dir = scratch(t)
  const { file } = throwaway(dir, 'courante')
  chmodSync(file, 0o644)
  assert.throws(() => loadPrivateKey({ keyFile: file }), /chmod 600/)
  assert.throws(() => loadPrivateKey({ env: { [KEY_ENV]: 'valeur-illisible' } }), (e) => /illisible/.test(e.message) && !e.message.includes('valeur-illisible'))
  assert.equal(loadPrivateKey({ env: {} }), null)
})

test('ligne de commande : sans clé, échec au tag et construction de recette laissée non signée', (t) => {
  const root = dist(scratch(t), 'linux')
  const before = readFileSync(join(root, 'manifest.json'), 'utf8')
  const env = { ...process.env, [KEY_ENV]: '' }
  const run = (...args) => spawnSync(process.execPath, [SCRIPT, 'sign', '--os', 'linux', '--dist', root, ...args], { encoding: 'utf8', env })
  assert.equal(run().status, 1)
  const optional = run('--optional')
  assert.equal(optional.status, 0, optional.stderr)
  assert.match(optional.stdout, /NON signées/)
  assert.equal(readFileSync(join(root, 'manifest.json'), 'utf8'), before)
  const refused = run('--key', 'valeur-en-argument')
  assert.equal(refused.status, 1)
  assert.ok(!refused.stderr.includes('valeur-en-argument'))
})

test('contrôle des fichiers livrés (issue #75) : conforme avant et après la signature, fichier changé refusé', async (t) => {
  const dir = scratch(t)
  const key = throwaway(dir, 'courante')
  const keys = parseUpdateKeys(key.line)
  for (const os of Object.keys(FILES)) {
    const root = dist(dir, os)
    const commit = 'a'.repeat(40)
    writeFileSync(join(root, 'manifest.json'), JSON.stringify({ ...manifestOf(root), commit }))
    const check = () => checkDist(root, { version: '0.18.0', commit })
    assert.deepEqual(check(), { errors: [], unlisted: [] }, os)
    await signDist({ os, dist: root, privateKey: key.privateKey, keys })
    assert.deepEqual(check(), { errors: [], unlisted: [] }, os)
    writeFileSync(join(root, FILES[os].at(-1).path), 'autre')
    assert.ok(check().errors.length, os)
  }
})

test('garde du tag : clés absentes, clé de secours absente', (t) => {
  const root = scratch(t)
  const [current, spare] = [throwaway(root, 'courante'), throwaway(root, 'secours')]
  const put = (path, text) => {
    mkdirSync(dirname(join(root, path)), { recursive: true })
    writeFileSync(join(root, path), text)
  }
  put('crates/agent/update-keys.txt', '# vide\n')
  assert.throws(() => checkRelease(root), /est vide/)
  put('crates/agent/update-keys.txt', `${current.line}\n`)
  assert.throws(() => checkRelease(root), /clé de secours/)
  put('crates/agent/update-keys.txt', `${current.line}\n${spare.line}\n`)
  assert.deepEqual(checkRelease(root), ['courante', 'secours'])
})

test('le fichier de clés du dépôt se lit, et les hôtes de l’agent exigent la signature', () => {
  assert.ok(Array.isArray(loadUpdateKeys()))
  for (const file of ['crates/agent/src/update/mod.rs', 'crates/agent-windows-host/src/update.rs']) {
    const text = readFileSync(join(ROOT, file), 'utf8')
    assert.match(text, /signature: SignaturePolicy::embedded\(\)/, file)
    assert.doesNotMatch(text, /SignaturePolicy::Disabled/, file)
  }
})
