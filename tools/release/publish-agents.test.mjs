// Tests de tools/release/publish-agents.mjs (job `version` de .seve/workflows/checks.yml) : plan tiré des
// trois manifestes, empreinte locale vérifiée avant tout envoi, publication idempotente contre une API
// simulée, jeton jamais en argument.
//
//   node --test tools/release/publish-agents.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { PublishError, WINDOWS_SIGNING_CONF, plan, publish } from './publish-agents.mjs'

const sha = (text) => createHash('sha256').update(text).digest('hex')

/** Écrit un artefact (fichiers + manifest.json) ; rend `{ dir, manifest }`. */
function artifact (root, name, version, files, signed = false) {
  const dir = join(root, name)
  const entries = files.map(({ path, content, ...rest }) => {
    mkdirSync(dirname(join(dir, path)), { recursive: true })
    writeFileSync(join(dir, path), content)
    return { path, size: content.length, sha256: sha(content), signed, ...rest }
  })
  const manifest = { product: 'rmm-agent', version, signed, files: entries }
  writeFileSync(join(dir, 'manifest.json'), JSON.stringify(manifest))
  return { dir, manifest }
}

function fixture (t, version = '0.2.0') {
  const root = mkdtempSync(join(tmpdir(), 'rmm-publish-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  return {
    windows: artifact(root, 'w', version, [
      { name: 'rmm-agent.exe', path: 'x86_64-pc-windows-msvc/rmm-agent.exe', target: 'x86_64-pc-windows-msvc', content: 'win-x64' },
      { name: 'rmm-agent.exe', path: 'aarch64-pc-windows-msvc/rmm-agent.exe', target: 'aarch64-pc-windows-msvc', content: 'win-arm' },
    ]),
    linux: artifact(root, 'l', version, [
      { name: 'rmm-agent', path: 'bin/x86_64-unknown-linux-gnu/rmm-agent', kind: 'binary', arch: 'x86_64', content: 'lin-bin' },
      { name: `rmm-agent_${version}-1_amd64.deb`, path: `packages/rmm-agent_${version}-1_amd64.deb`, kind: 'deb', arch: 'x86_64', content: 'deb' },
      { name: `rmm-agent-${version}-1.aarch64.rpm`, path: `packages/rmm-agent-${version}-1.aarch64.rpm`, kind: 'rpm', arch: 'aarch64', content: 'rpm' },
    ]),
    macos: artifact(root, 'm', version, [
      { name: 'rmm-agent', path: 'bin/aarch64-apple-darwin/rmm-agent', kind: 'binary', arch: 'arm64', content: 'thin' },
      { name: 'rmm-agent', path: 'bin/universal-apple-darwin/rmm-agent', kind: 'binary', arch: 'universal', content: 'universal' },
      { name: `rmm-agent-macos-${version}.tar.gz`, path: `archives/rmm-agent-macos-${version}.tar.gz`, kind: 'archive', arch: 'universal', content: 'tgz' },
    ]),
  }
}

test('plan : binaires Windows, binaire et paquets Linux, binaire universel macOS pour les deux architectures', (t) => {
  const { version, items } = plan(fixture(t))
  assert.equal(version, '0.2.0')
  assert.deepEqual(items.map((i) => `${i.os_family}/${i.arch}/${i.kind}/${i.file_name}`), [
    'windows/x86_64/binary/rmm-agent.exe',
    'windows/aarch64/binary/rmm-agent.exe',
    'linux/x86_64/binary/rmm-agent',
    'linux/x86_64/deb/rmm-agent_0.2.0-1_amd64.deb',
    'linux/aarch64/rpm/rmm-agent-0.2.0-1.aarch64.rpm',
    'macos/x86_64/binary/rmm-agent',
    'macos/aarch64/binary/rmm-agent',
  ])
  assert.equal(items[5].sha256, sha('universal'))
})

test('plan : signature cohérente par système, systèmes différents admis (macOS signé, Windows non)', (t) => {
  const sources = fixture(t)
  sources.macos.manifest.signed = true
  for (const entry of sources.macos.manifest.files) entry.signed = entry.arch === 'universal'
  assert.equal(plan(sources).items.length, 7)
})

test('plan : manifeste partiellement signé refusé avant tout envoi (issue #39)', (t) => {
  const sources = fixture(t)
  // Paquets signés, binaire de mise à jour non : le cas que l'ancien finalize.sh Linux produisait.
  sources.linux.manifest.signed = true
  for (const entry of sources.linux.manifest.files) entry.signed = entry.kind !== 'binary'
  assert.throws(() => plan(sources), /signature partielle.*bin\/x86_64-unknown-linux-gnu\/rmm-agent signed: false/)
  const windows = fixture(t)
  windows.windows.manifest.files[1].signed = true
  assert.throws(() => plan(windows), /signature partielle/)
})

test('plan : signature Windows active (ADR 0032), exe non signé refusé avant tout envoi', (t) => {
  const sources = fixture(t)
  assert.throws(() => plan(sources, { windowsSigningRequired: true }), /agent Windows non signé par Azure Artifact Signing \(signed: false/)
  // Signé, mais par un autre moyen qu'Azure (secret BuildKit `signing`) : refusé aussi.
  sources.windows.manifest.signed = true
  sources.windows.manifest.signing = 'custom'
  for (const entry of sources.windows.manifest.files) entry.signed = true
  assert.throws(() => plan(sources, { windowsSigningRequired: true }), /signing: custom/)
  sources.windows.manifest.signing = 'azure'
  assert.equal(plan(sources, { windowsSigningRequired: true }).items.filter((i) => i.os_family === 'windows').length, 2)
  // Signature active mais un seul exe signé : signature partielle refusée.
  sources.windows.manifest.files[1].signed = false
  assert.throws(() => plan(sources, { windowsSigningRequired: true }), /signature partielle/)
})

test('plan : signature Windows inactive, exe non signé accepté', (t) => {
  assert.equal(plan(fixture(t)).items.filter((i) => i.os_family === 'windows').length, 2)
})

test('la configuration qui active la signature Windows existe dans le dépôt', () => {
  assert.ok(existsSync(WINDOWS_SIGNING_CONF), 'build/agent-windows/signature-azure.conf : signature Windows active (ADR 0032)')
})

test('plan : manifeste sans champ « signed » refusé', (t) => {
  const sources = fixture(t)
  delete sources.windows.manifest.signed
  assert.throws(() => plan(sources), /sans champ « signed »/)
})

test('plan : versions différentes refusées', (t) => {
  const sources = fixture(t)
  sources.linux.manifest.version = '0.2.1'
  assert.throws(() => plan(sources), PublishError)
})

/** API simulée : liste, puis PUT qui calcule l'empreinte du corps comme le serveur. */
function fakeApi (existing = [], { transports = true } = {}) {
  const calls = []
  const doFetch = async (url, init = {}) => {
    calls.push({ url, init })
    if (!init.method) return new Response(JSON.stringify({ items: existing }), { status: 200 })
    const body = Buffer.from(await init.body.arrayBuffer())
    const query = new URL(url).searchParams
    return new Response(JSON.stringify({ id: 'r', version: query.get('version'), sha256: sha(body), ...(transports && { update_signature: query.get('signature') }) }), { status: 201 })
  }
  return { calls, doFetch }
}

test('publication : jeton en en-tête, paramètres en requête, fichier en corps, déjà publié sauté', async (t) => {
  const p = plan(fixture(t))
  const { calls, doFetch } = fakeApi([
    { version: '0.2.0', os_family: 'windows', arch: 'x86_64', kind: 'binary', sha256: sha('win-x64') },
  ])
  const result = await publish({ api: 'https://c.test/api/v1/', token: 'jeton', plan: p, fetch: doFetch, log: () => {} })
  assert.deepEqual(result, { published: 6, skipped: 1 })
  const puts = calls.filter((c) => c.init.method === 'PUT')
  assert.equal(puts.length, 6)
  assert.equal(puts[0].init.headers.Authorization, 'Bearer jeton')
  assert.equal(puts[0].url, 'https://c.test/api/v1/agent-releases?version=0.2.0&os_family=windows&arch=aarch64&kind=binary&file_name=rmm-agent.exe')
  assert.ok(puts.every((c) => !c.url.includes('jeton')))
})

test('publication : une version déjà publiée avec une autre empreinte est une erreur', async (t) => {
  const p = plan(fixture(t))
  const { doFetch } = fakeApi([{ version: '0.2.0', os_family: 'windows', arch: 'x86_64', kind: 'binary', sha256: sha('autre') }])
  await assert.rejects(publish({ api: 'https://c.test/api/v1', token: 'jeton', plan: p, fetch: doFetch, log: () => {} }), /autre empreinte/)
})

test('publication : signature de mise à jour envoyée, vérifiée au retour, exigée d’une version déjà publiée', async (t) => {
  const p = plan(fixture(t))
  const item = p.items.find((i) => i.os_family === 'windows' && i.arch === 'x86_64')
  item.update_signature = `v1:${'ab'.repeat(64)}`
  const run = (doFetch) => publish({ api: 'https://c.test/api/v1', token: 'jeton', plan: { ...p, items: [item] }, fetch: doFetch, log: () => {} })
  const row = { version: '0.2.0', os_family: 'windows', arch: 'x86_64', kind: 'binary', sha256: item.sha256 }

  const current = fakeApi()
  assert.deepEqual(await run(current.doFetch), { published: 1, skipped: 0 })
  assert.equal(new URL(current.calls[1].url).searchParams.get('signature'), item.update_signature)
  assert.deepEqual(await run(fakeApi([{ ...row, update_signature: item.update_signature }]).doFetch), { published: 0, skipped: 1 })
  await assert.rejects(run(fakeApi([{ ...row, update_signature: null }]).doFetch), /déjà publiée sans signature/)

  // Serveur antérieur : reconnu à sa liste, rien n’est envoyé ; liste vide, reconnu à sa réponse.
  const old = fakeApi([{ ...row, version: '0.1.0' }])
  await assert.rejects(run(old.doFetch), /ne transmet pas la signature/)
  assert.equal(old.calls.length, 1)
  await assert.rejects(run(fakeApi([], { transports: false }).doFetch), /sans sa signature/)
})

test('fichier altéré après le manifeste : rien n’est envoyé', async (t) => {
  const sources = fixture(t)
  writeFileSync(join(sources.windows.dir, 'x86_64-pc-windows-msvc/rmm-agent.exe'), 'altéré')
  const { calls, doFetch } = fakeApi()
  await assert.rejects(publish({ api: 'https://c.test/api/v1', token: 'jeton', plan: plan(sources), fetch: doFetch, log: () => {} }), /SHA-256/)
  assert.equal(calls.length, 0)
})

test('sans jeton : refus clair ; à blanc : aucun appel', async (t) => {
  const p = plan(fixture(t))
  const { calls, doFetch } = fakeApi()
  await assert.rejects(publish({ api: 'https://c.test/api/v1', token: undefined, plan: p, fetch: doFetch, log: () => {} }), /RMM_JWT/)
  const lines = []
  await publish({ api: 'https://c.test/api/v1', token: undefined, plan: p, dryRun: true, fetch: doFetch, log: (l) => lines.push(l) })
  assert.equal(lines.length, 7)
  assert.equal(calls.length, 0)
})

/** Artefact de l'agent Android (`build/agent-android/package.sh`), signé par la clé de production ou non. */
function androidArtifact (t, { version = '0.2.0', signing = 'release', publishable = signing === 'release' } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'rmm-publish-android-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const name = signing === 'release' ? `rmm-agent-${version}.apk` : `rmm-agent-${version}-debug-NON-PUBLIABLE.apk`
  const source = artifact(root, 'a', version, [{ name, path: `apk/${name}`, kind: 'apk', arch: 'universal', signing, content: `apk-${signing}` }])
  Object.assign(source.manifest, { product: 'rmm-agent-android', signing, publishable })
  return source
}

test('plan : l’APK de production est publié en binaire Android pour les deux architectures', (t) => {
  const { version, items } = plan({ ...fixture(t), android: androidArtifact(t) })
  assert.equal(version, '0.2.0')
  const android = items.filter((i) => i.os_family === 'android')
  assert.deepEqual(android.map((i) => `${i.arch}/${i.kind}/${i.file_name}`), [
    'aarch64/binary/rmm-agent-0.2.0.apk',
    'x86_64/binary/rmm-agent-0.2.0.apk',
  ])
  assert.ok(android.every((i) => i.sha256 === sha('apk-release')))
})

test('plan : un APK non publiable est refusé, avant tout envoi', (t) => {
  assert.throws(() => plan({ android: androidArtifact(t, { signing: 'debug' }) }), /non publiable/)
  // Manifeste qui se dit publiable mais dont l'APK n'est pas signé par la clé de production.
  const forged = androidArtifact(t)
  forged.manifest.files[0].signing = 'debug'
  assert.throws(() => plan({ android: forged }), /non publiable/)
  // `publishable` absent ou d'un autre type que le booléen vrai.
  const missing = androidArtifact(t)
  delete missing.manifest.publishable
  assert.throws(() => plan({ android: missing }), /non publiable/)
  const text = androidArtifact(t)
  text.manifest.publishable = 'true'
  assert.throws(() => plan({ android: text }), /non publiable/)
  // Un manifeste d'un autre produit passé pour Android.
  const other = androidArtifact(t)
  other.manifest.product = 'rmm-agent'
  assert.throws(() => plan({ android: other }), /agent Android/)
})
