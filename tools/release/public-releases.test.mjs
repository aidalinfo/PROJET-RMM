// Tests de tools/release/public-releases.mjs (issue #210) : import d'une release publique contre un serveur
// de releases simulé, puis plan() de publish-agents.mjs sur le résultat. Cas : empreinte fausse, fichier
// manquant, version inconnue, signature incohérente, APK non publiable, configuration surchargée.
//
//   node --test tools/release/public-releases.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash, sign } from 'node:crypto'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { PublishError, parseArgs, plan } from './publish-agents.mjs'
import { loadPublicConfig, selectEntries, stagePublicRelease } from './public-releases.mjs'
import { keygen, loadPrivateKey, updateMessage, updateTargets } from './sign-update.mjs'

const sha = (text) => createHash('sha256').update(text).digest('hex')
const BASE = 'https://releases.test/public/r'
const ID = (n) => String(n).repeat(32)

const CONFIG = {
  baseUrl: BASE,
  channels: [
    { name: 'agent-windows-x86_64', id: ID(1), os: 'windows', select: { target: 'x86_64-pc-windows-msvc' } },
    { name: 'agent-windows-aarch64', id: ID(2), os: 'windows', select: { target: 'aarch64-pc-windows-msvc' } },
    { name: 'agent-linux', id: ID(3), os: 'linux', select: { kind: ['deb', 'rpm'] } },
    { name: 'agent-macos', id: ID(4), os: 'macos', select: { kind: 'binary', arch: 'universal' } },
    { name: 'agent-android', id: ID(5), os: 'android', select: { kind: 'apk' } },
  ],
}

/** Serveur de releases simulé : `channels[id] = { version: { manifest, files: { nom: contenu } } }`. */
function world (version = '0.16.0') {
  const win = { product: 'rmm-agent', version, signed: true, signing: 'azure', files: [
    { name: 'rmm-agent.exe', path: 'x86_64-pc-windows-msvc/rmm-agent.exe', target: 'x86_64-pc-windows-msvc', sha256: sha('w-x64'), signed: true },
    { name: 'rmm-agent.exe', path: 'aarch64-pc-windows-msvc/rmm-agent.exe', target: 'aarch64-pc-windows-msvc', sha256: sha('w-arm'), signed: true },
  ] }
  const linux = { product: 'rmm-agent-linux', version, signed: false, files: [
    { name: 'rmm-agent_0-1_amd64.deb', path: 'packages/rmm-agent_0-1_amd64.deb', kind: 'deb', arch: 'x86_64', sha256: sha('deb'), signed: false },
    { name: 'rmm-agent-0-1.aarch64.rpm', path: 'packages/rmm-agent-0-1.aarch64.rpm', kind: 'rpm', arch: 'aarch64', sha256: sha('rpm'), signed: false },
    { name: 'rmm-agent', path: 'bin/x86_64-unknown-linux-gnu/rmm-agent', kind: 'binary', arch: 'x86_64', sha256: sha('lin-bin'), signed: false },
  ] }
  const macos = { product: 'rmm-agent-macos', version, signed: true, signing: 'internal', files: [
    { name: 'rmm-agent', path: 'bin/aarch64-apple-darwin/rmm-agent', kind: 'binary', arch: 'aarch64', sha256: sha('thin'), signed: false },
    { name: 'rmm-agent', path: 'bin/universal-apple-darwin/rmm-agent', kind: 'binary', arch: 'universal', sha256: sha('uni'), signed: true },
  ] }
  const android = { product: 'rmm-agent-android', version, signing: 'release', publishable: true, files: [
    { name: `rmm-agent-${version}.apk`, path: `apk/rmm-agent-${version}.apk`, kind: 'apk', arch: 'universal', sha256: sha('apk'), signing: 'release' },
    { name: `rmm-agent-${version}.aab`, path: `aab/rmm-agent-${version}.aab`, kind: 'aab', arch: 'universal', sha256: sha('aab'), signing: 'release' },
  ] }
  const releases = {
    [ID(1)]: { manifest: win, files: { 'rmm-agent.exe': 'w-x64' } },
    [ID(2)]: { manifest: win, files: { 'rmm-agent.exe': 'w-arm' } },
    [ID(3)]: { manifest: linux, files: { 'rmm-agent_0-1_amd64.deb': 'deb', 'rmm-agent-0-1.aarch64.rpm': 'rpm' } },
    [ID(4)]: { manifest: macos, files: { 'rmm-agent': 'uni' } },
    [ID(5)]: { manifest: android, files: { [`rmm-agent-${version}.apk`]: 'apk' } },
  }
  for (const r of Object.values(releases)) r.files['manifest.json'] = JSON.stringify(r.manifest)
  return { version, releases, calls: [] }
}

/** `fetch` simulé : page JSON de la release et fichiers ; `tamper` change le contenu servi d'un fichier. */
function serve (w, { tamper = {} } = {}) {
  return async (url) => {
    w.calls.push(url)
    const m = new RegExp(`^${BASE}/([0-9]{32})/releases/([^/]+)(?:/files/(.+))?$`).exec(url)
    const release = m && w.releases[m[1]]
    if (!release || (m[2] !== w.version && m[2] !== 'latest')) return new Response('{"error":"not found"}', { status: 404 })
    if (!m[3]) {
      const files = Object.entries(release.files).map(([name, content]) => ({ name, bytes: Buffer.byteLength(content), sha256: sha(content), signature: null }))
      return new Response(JSON.stringify({ version: w.version, files }), { status: 200 })
    }
    const name = decodeURIComponent(m[3])
    if (!(name in release.files)) return new Response('', { status: 404 })
    return new Response(tamper[name] ?? release.files[name], { status: 200 })
  }
}

function scratch (t) {
  const dir = mkdtempSync(join(tmpdir(), 'rmm-public-test-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

test('import : tous les canaux vérifiés, plan identique à celui d’un dist local, Windows signé Azure exigé', async (t) => {
  const w = world()
  const { version, sources } = await stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w) })
  assert.equal(version, '0.16.0')
  const p = plan(sources, { windowsSigningRequired: true })
  assert.deepEqual(p.items.map((i) => `${i.os_family}/${i.arch}/${i.kind}/${i.file_name}`), [
    'windows/x86_64/binary/rmm-agent.exe',
    'windows/aarch64/binary/rmm-agent.exe',
    'linux/x86_64/deb/rmm-agent_0-1_amd64.deb',
    'linux/aarch64/rpm/rmm-agent-0-1.aarch64.rpm',
    'macos/x86_64/binary/rmm-agent',
    'macos/aarch64/binary/rmm-agent',
    'android/aarch64/binary/rmm-agent-0.16.0.apk',
    'android/x86_64/binary/rmm-agent-0.16.0.apk',
  ])
  assert.equal(p.items[0].sha256, sha('w-x64'))
  assert.equal(p.items[1].sha256, sha('w-arm'))
  assert.equal(readFileSync(p.items[0].path, 'utf8'), 'w-x64')
})

test('import : « latest » est résolu sur le premier canal puis figé pour les autres', async (t) => {
  const w = world()
  const { version } = await stagePublicRelease({ config: CONFIG, version: 'latest', dir: scratch(t), fetch: serve(w) })
  assert.equal(version, '0.16.0')
  assert.ok(w.calls.filter((u) => u.includes('/releases/latest')).length === 1)
})

test('empreinte fausse : refusée avant tout envoi', async (t) => {
  const w = world()
  await assert.rejects(
    stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w, { tamper: { 'rmm-agent_0-1_amd64.deb': 'altéré' } }) }),
    /agent-linux rmm-agent_0-1_amd64\.deb.*la page publique annonce/,
  )
})

test('empreinte du manifeste différente de celle de la page : refusée', async (t) => {
  const w = world()
  w.releases[ID(3)].manifest.files[0].sha256 = sha('autre')
  w.releases[ID(3)].files['manifest.json'] = JSON.stringify(w.releases[ID(3)].manifest)
  await assert.rejects(stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w) }), /le manifeste annonce .*, la page publique/)
})

test('manifest.json altéré en route : refusé', async (t) => {
  const w = world()
  await assert.rejects(stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w, { tamper: { 'manifest.json': '{"version":"0.16.0","files":[]}' } }) }), /manifest\.json.*la page publique annonce/)
})

test('fichier manquant sur la page publique : refusé', async (t) => {
  const w = world()
  delete w.releases[ID(3)].files['rmm-agent-0-1.aarch64.rpm']
  await assert.rejects(stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w) }), /fichier manquant sur la page publique : rmm-agent-0-1\.aarch64\.rpm/)
})

test('version inconnue : erreur claire', async (t) => {
  await assert.rejects(stagePublicRelease({ config: CONFIG, version: '9.9.9', dir: scratch(t), fetch: serve(world()) }), /agent-windows-x86_64 9\.9\.9 : introuvable/)
})

test('signature incohérente entre manifeste et fichiers : refusée par plan()', async (t) => {
  const w = world()
  w.releases[ID(1)].manifest.files[0].signed = false
  w.releases[ID(1)].files['manifest.json'] = JSON.stringify(w.releases[ID(1)].manifest)
  w.releases[ID(2)].manifest = w.releases[ID(1)].manifest
  w.releases[ID(2)].files['manifest.json'] = w.releases[ID(1)].files['manifest.json']
  const { sources } = await stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w) })
  assert.throws(() => plan(sources), /signature partielle/)
})

test('Windows non signé par Azure : refusé tant que la signature est active', async (t) => {
  const w = world()
  for (const id of [ID(1), ID(2)]) {
    w.releases[id].manifest = { ...w.releases[id].manifest, signed: false, signing: undefined, files: w.releases[id].manifest.files.map((e) => ({ ...e, signed: false })) }
    w.releases[id].files['manifest.json'] = JSON.stringify(w.releases[id].manifest)
  }
  const { sources } = await stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w) })
  assert.throws(() => plan(sources, { windowsSigningRequired: true }), /non signé par Azure/)
  assert.equal(plan(sources).items.filter((i) => i.os_family === 'windows').length, 2)
})

test('APK non publiable : refusé', async (t) => {
  const w = world()
  w.releases[ID(5)].manifest.publishable = false
  w.releases[ID(5)].files['manifest.json'] = JSON.stringify(w.releases[ID(5)].manifest)
  const { sources } = await stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w) })
  assert.throws(() => plan(sources), /APK non publiable/)
})

test('manifestes des canaux d’un même système incohérents : refusés', async (t) => {
  const w = world()
  w.releases[ID(2)].manifest = { ...w.releases[ID(2)].manifest, commit: 'autre' }
  w.releases[ID(2)].files['manifest.json'] = JSON.stringify(w.releases[ID(2)].manifest)
  await assert.rejects(stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w) }), /incohérent avec les autres canaux windows/)
})

test('chemin du manifeste qui sort du dossier : refusé', async (t) => {
  const w = world()
  w.releases[ID(4)].manifest.files[1].path = '../../evil'
  w.releases[ID(4)].files['manifest.json'] = JSON.stringify(w.releases[ID(4)].manifest)
  await assert.rejects(stagePublicRelease({ config: CONFIG, dir: scratch(t), fetch: serve(w) }), /chemin de fichier suspect/)
})

test('selectEntries : valeur ou liste de valeurs', () => {
  const manifest = { files: [{ kind: 'deb' }, { kind: 'binary' }, { kind: 'rpm' }] }
  assert.deepEqual(selectEntries(manifest, { kind: ['deb', 'rpm'] }), [{ kind: 'deb' }, { kind: 'rpm' }])
  assert.deepEqual(selectEntries(manifest, { kind: 'binary' }), [{ kind: 'binary' }])
})

test('configuration versionnée : valide, https, sept canaux, surchargeable', () => {
  const config = loadPublicConfig()
  assert.equal(config.channels.length, 7)
  assert.ok(config.baseUrl.startsWith('https://'))
  assert.equal(loadPublicConfig({ baseUrl: 'https://miroir.test/r/' }).baseUrl, 'https://miroir.test/r')
  assert.equal(loadPublicConfig({ baseUrl: 'http://localhost:8080/r' }).baseUrl, 'http://localhost:8080/r')
  assert.throws(() => loadPublicConfig({ baseUrl: 'http://miroir.test/r' }), /hors https/)
  assert.throws(() => loadPublicConfig({ baseUrl: 'pas une url' }), PublishError)
  const dir = scratch({ after: () => {} })
  const file = join(dir, 'c.json')
  writeFileSync(file, JSON.stringify({ baseUrl: BASE, channels: { x: { id: 'court', os: 'linux', select: {} } } }))
  assert.throws(() => loadPublicConfig({ file }), /canal x invalide/)
  rmSync(dir, { recursive: true, force: true })
})

test('aucune adresse de releases en dur hors du fichier de configuration', () => {
  for (const file of ['publish-agents.mjs', 'public-releases.mjs']) {
    assert.doesNotMatch(readFileSync(new URL(`./${file}`, import.meta.url), 'utf8'), /seve\.pulsemyit\.fr|[0-9a-f]{32}/)
  }
  assert.ok(existsSync(new URL('./public-releases.json', import.meta.url)))
})

test('options : --from-public, jeton jamais en argument, combinaisons refusées', () => {
  assert.equal(parseArgs(['--from-public', '--api', 'https://c.test/api/v1', '--version', '0.16.0']).version, '0.16.0')
  assert.equal(parseArgs(['--from-public', '--api', 'https://c.test/api/v1', '--public-url', 'https://m.test']).publicUrl, 'https://m.test')
  assert.throws(() => parseArgs(['--from-public', '--api', 'u', '--windows', 'd']), /ne se combine pas/)
  assert.throws(() => parseArgs(['--api', 'u', '--windows', 'd', '--version', '1.0.0']), /demandent --from-public/)
  assert.throws(() => parseArgs(['--from-public', '--api', 'u', '--jwt', 'secret']), /option inconnue/)
})

/** Signe les binaires de mise à jour de `w` (ADR 0044) avec une clé jetable. */
function signWorld (w, privateKey) {
  const contents = new Map(['w-x64', 'w-arm', 'lin-bin', 'uni'].map((text) => [sha(text), text]))
  for (const [index, channel] of CONFIG.channels.entries()) {
    if (channel.os === 'android') continue
    const release = w.releases[ID(index + 1)]
    for (const entry of release.manifest.files) {
      const targets = updateTargets(channel.os, entry)
      if (!targets.length) continue
      entry.size = Buffer.byteLength(contents.get(entry.sha256))
      entry.update_signatures = Object.fromEntries(targets.map((target) => {
        const message = updateMessage({ version: w.version, target, size: entry.size, sha256: entry.sha256 })
        return [target, `v1:${sign(null, Buffer.from(message), privateKey).toString('hex')}`]
      }))
    }
    release.files['manifest.json'] = JSON.stringify(release.manifest)
  }
}

/**
 * Dépôt réduit pour lancer le CLI avec les clés publiques `keys` : les scripts lisent toujours
 * `crates/agent/update-keys.txt` de leur propre dépôt, sans option ni variable pour en changer.
 */
function checkout (t, keys) {
  const root = realpathSync(scratch(t))
  const files = ['publish-agents.mjs', 'public-releases.mjs', 'public-releases.json', 'sign-update.mjs', 'versions-retirees.mjs', 'versions-retirees.json', 'errors.mjs'].map((f) => `tools/release/${f}`)
  for (const file of [...files, 'build/agent-windows/signature-azure.conf']) {
    mkdirSync(dirname(join(root, file)), { recursive: true })
    copyFileSync(new URL(`../../${file}`, import.meta.url), join(root, file))
  }
  mkdirSync(join(root, 'crates/agent'), { recursive: true })
  writeFileSync(join(root, 'crates/agent/update-keys.txt'), keys)
  return join(root, 'tools/release/publish-agents.mjs')
}

test('CLI de bout en bout : --from-public --dry-run contre un serveur de releases local, code 0, aucun envoi', async (t) => {
  const { createServer } = await import('node:http')
  const { spawn } = await import('node:child_process')
  const w = world()
  const server = createServer(async (req, res) => {
    const response = await serve(w)(`${BASE}${req.url.replace('/public/r', '')}`)
    res.writeHead(response.status)
    res.end(Buffer.from(await response.arrayBuffer()))
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const base = `http://127.0.0.1:${server.address().port}`
  const dir = scratch(t)
  const channels = Object.fromEntries(CONFIG.channels.map(({ name, ...c }) => [name, c]))
  const file = join(dir, 'canaux.json')
  writeFileSync(file, JSON.stringify({ baseUrl: base, channels }))
  const run = async (script) => {
    const child = spawn(process.execPath, [script, '--from-public', '--api', 'https://c.test/api/v1', '--public-config', file, '--dry-run'], { env: { ...process.env, RMM_JWT: '' } })
    let out = ''
    child.stdout.on('data', (d) => { out += d })
    child.stderr.on('data', (d) => { out += d })
    return { code: await new Promise((resolve) => child.on('close', resolve)), out }
  }
  const refused = async (script, reason) => {
    const { code, out } = await run(script)
    assert.equal(code, 1, out)
    assert.match(out, reason)
    assert.doesNotMatch(out, /à publier/)
  }

  // Clé jetable, créée ici : publique dans le dépôt réduit, privée pour signer les artefacts servis.
  const keyFile = join(dir, 'essai.key')
  const script = checkout(t, `${keygen({ out: keyFile, name: 'essai' })}\n`)
  // Artefacts sans signature de mise à jour : refusés.
  await refused(script, /signature de mise à jour absente/)
  signWorld(w, loadPrivateKey({ keyFile }))
  const { code, out } = await run(script)
  assert.equal(code, 0, out)
  assert.match(out, /à publier : 0\.16\.0 windows\/x86_64\/binary rmm-agent\.exe /)
  assert.match(out, /à publier : 0\.16\.0 android\/aarch64\/binary rmm-agent-0\.16\.0\.apk /)
  // Mêmes artefacts signés, fichier de clés vide : refusés.
  await refused(checkout(t, '# aucune clé\n'), /update-keys\.txt est vide/)
  // Mêmes artefacts signés, version retirée (issue #75) : une signature valable ne lève pas le retrait.
  const retired = checkout(t, readFileSync(join(dirname(script), '../../crates/agent/update-keys.txt'), 'utf8'))
  writeFileSync(join(dirname(retired), 'versions-retirees.json'), JSON.stringify({ versions: [{ version: '0.16.0', date: '2026-12-01', motif: 'essai', remplacee_par: null }] }))
  await refused(retired, /0\.16\.0 retirée/)
  // Une empreinte fausse arrête le CLI avec un code d'erreur, sans « à publier ».
  w.releases[ID(3)].manifest.files[0].sha256 = sha('autre')
  w.releases[ID(3)].files['manifest.json'] = JSON.stringify(w.releases[ID(3)].manifest)
  await refused(script, /le manifeste annonce/)
})
