// Tests de tools/release/paquet-livraison.mjs (job `version` de .seve/workflows/checks.yml, issue #75).
// Pièces synthétiques, de la forme relevée sur la 0.17.20 : un manifeste Windows commun à deux canaux, des
// binaires macOS fins non signés à côté de l'universel signé, un AAB au manifeste jamais publié, une gate
// `untrusted`, des runs de construction `delivery`. Dépôt git et archives OCI réels, créés pour l'essai.
//
//   node --test tools/release/paquet-livraison.test.mjs
import { after, before, test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import { appendFileSync, chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { archiveCommit, assemble, checkSignatures, describe, inspectOci, parseArgs, parseSums, verify } from './paquet-livraison.mjs'
import { KEYS_FILE, updateMessage } from './sign-update.mjs'

const sha = (data) => createHash('sha256').update(data).digest('hex')
const V = '1.2.3'
let base // dépôt et pièces modèles, copiées par chaque test
let repo
let commit
// Clé de mise à jour jetable (ADR 0044) : publique dans les sources du dépôt d'essai.
const updateKey = generateKeyPairSync('ed25519')
const signed = (content, targets, version = V) => Object.fromEntries(targets.map((target) => [target, `v1:${sign(null, Buffer.from(updateMessage({ version, target, size: Buffer.byteLength(content), sha256: sha(content) })), updateKey.privateKey).toString('hex')}`]))

const write = (root, path, content) => {
  mkdirSync(dirname(join(root, path)), { recursive: true })
  writeFileSync(join(root, path), typeof content === 'string' || Buffer.isBuffer(content) ? content : JSON.stringify(content))
}
const read = (root, path) => JSON.parse(readFileSync(join(root, path), 'utf8'))
const edit = (root, path, change) => { const o = read(root, path); change(o); write(root, path, o) }

/** Archive OCI d'une image d'une couche ; rend son empreinte. */
function oci (target, { revision, architecture = 'amd64', corrupt = false }) {
  const dir = mkdtempSync(join(base, 'oci-'))
  const blob = (data) => { const hex = sha(data); write(dir, `blobs/sha256/${hex}`, data); return { digest: `sha256:${hex}`, size: data.length } }
  const layer = blob(Buffer.from(`couche ${revision} ${architecture}`))
  const config = blob(Buffer.from(JSON.stringify({ os: 'linux', architecture, config: { Labels: revision ? { 'org.opencontainers.image.revision': revision } : {} } })))
  const manifest = blob(Buffer.from(JSON.stringify({ schemaVersion: 2, config, layers: [layer] })))
  if (corrupt) writeFileSync(join(dir, 'blobs/sha256', layer.digest.slice(7)), 'autre couche')
  write(dir, 'index.json', { schemaVersion: 2, manifests: [manifest] })
  mkdirSync(dirname(target), { recursive: true })
  execFileSync('tar', ['-cf', target, '-C', dir, '.'])
  return manifest.digest
}

function release (root, channel, run, workflowName, files) {
  const sums = Object.entries(files).map(([name, c]) => `${sha(c)}  ${name}\n`).join('')
  const all = channel.startsWith('agent-') ? { ...files, SHA256SUMS: sums } : files
  for (const [name, content] of Object.entries(all)) write(root, `releases/${channel}/fichiers/${name}`, content)
  write(root, `releases/${channel}/release.json`, { channel, version: V, sha: commit, run: { id: run, workflowName }, visibility: 'public', files: Object.entries(all).map(([name, c]) => ({ name, bytes: Buffer.byteLength(c), sha256: sha(c), signature: null })) })
}

before(() => {
  base = mkdtempSync(join(tmpdir(), 'rmm-paquet-test-'))
  repo = join(base, 'repo')
  mkdirSync(repo)
  const git = (...args) => execFileSync('git', ['-C', repo, '-c', 'user.name=essai', '-c', 'user.email=essai@example.invalid', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' }).trim()
  git('init', '-q')
  write(repo, 'apps/console/package.json', { version: V })
  for (const f of ['Cargo.lock', 'pnpm-lock.yaml', 'build/server/Dockerfile', 'LICENSE', 'NOTICE', 'SECURITY.md', 'docs/exploitation/notes-de-version.md', 'docs/exploitation/sauvegarde.md', 'docs/recette/fiche.md', 'docs/adr/0001-essai.md']) write(repo, f, `contenu de ${f}\n`)
  write(repo, 'docs/certification/cspn/README.md', '# Dossier\n')
  write(repo, KEYS_FILE, `courante ${Buffer.from(updateKey.publicKey.export({ format: 'jwk' }).x, 'base64url').toString('hex')}\n`)
  const evaluation = (candidate) => write(repo, 'docs/certification/cspn/13-manifeste-evaluation.json', { candidate, documents: [{ path: 'docs/certification/cspn/README.md', sha256: sha('# Dossier\n'), bytes: 10 }] })
  evaluation({ version: null, source_commit: null })
  git('add', '.')
  git('commit', '-qm', 'version')
  commit = git('rev-parse', 'HEAD')

  const root = join(base, 'pieces')
  const windows = { version: V, commit, signed: true, signing: 'azure', files: [
    { name: 'rmm-agent.exe', path: 'x86_64-pc-windows-msvc/rmm-agent.exe', target: 'x86_64-pc-windows-msvc', sha256: sha('exe x64'), signed: true, update_signatures: signed('exe x64', ['windows/x86_64']) },
    { name: 'rmm-agent.exe', path: 'aarch64-pc-windows-msvc/rmm-agent.exe', target: 'aarch64-pc-windows-msvc', sha256: sha('exe arm'), signed: true, update_signatures: signed('exe arm', ['windows/aarch64']) },
  ] }
  release(root, 'agent-windows-x86_64', 'r_win', 'agent-windows', { 'rmm-agent.exe': 'exe x64', 'manifest.json': JSON.stringify(windows) })
  release(root, 'agent-windows-aarch64', 'r_win', 'agent-windows', { 'rmm-agent.exe': 'exe arm', 'manifest.json': JSON.stringify(windows) })
  const mac = mkdtempSync(join(base, 'mac-'))
  write(mac, `rmm-agent-macos-${V}/rmm-agent`, 'universel')
  execFileSync('tar', ['-czf', join(mac, 'a.tar.gz'), '-C', mac, `rmm-agent-macos-${V}`])
  const tgz = readFileSync(join(mac, 'a.tar.gz'))
  const macos = { version: V, commit, signed: true, signing: 'internal', files: [
    { name: 'rmm-agent', path: 'bin/x86_64-apple-darwin/rmm-agent', kind: 'binary', arch: 'x86_64', sha256: sha('fin'), signed: false },
    { name: 'rmm-agent', path: 'bin/universal-apple-darwin/rmm-agent', kind: 'binary', arch: 'universal', sha256: sha('universel'), signed: true, update_signatures: signed('universel', ['macos/x86_64', 'macos/aarch64']) },
    { name: `rmm-agent-macos-${V}.tar.gz`, path: `archives/rmm-agent-macos-${V}.tar.gz`, kind: 'archive', arch: 'universal', sha256: sha(tgz), signed: true },
  ] }
  release(root, 'agent-macos', 'r_mac', 'agent-macos', { 'rmm-agent': 'universel', [`rmm-agent-macos-${V}.tar.gz`]: tgz, 'manifest.json': JSON.stringify(macos) })
  const android = { version: V, commit, signing: 'release', publishable: true, files: [
    { name: `rmm-agent-${V}.apk`, path: `apk/rmm-agent-${V}.apk`, kind: 'apk', sha256: sha('apk'), signing: 'release' },
    { name: `rmm-agent-${V}.aab`, path: `aab/rmm-agent-${V}.aab`, kind: 'aab', sha256: sha('aab'), signing: 'release' },
  ] }
  release(root, 'agent-android', 'r_apk', 'agent-android', { [`rmm-agent-${V}.apk`]: 'apk', 'manifest.json': JSON.stringify(android) })
  const linux = { version: V, commit, signed: false, files: [{ name: 'a.deb', path: 'packages/a.deb', kind: 'deb', arch: 'x86_64', sha256: sha('deb'), signed: false }] }
  release(root, 'agent-linux', 'r_lin', 'agent-linux', { 'a.deb': 'deb', 'manifest.json': JSON.stringify(linux) })
  oci(join(base, 'server.tar'), { revision: commit })
  release(root, 'rmm-server-linux-amd64', 'r_img', 'images', { 'rmm-server-linux-amd64.tar': readFileSync(join(base, 'server.tar')) })
  for (const name of ['rmm-server', 'rmm-console', 'rmm-caddy']) {
    const digest = oci(join(root, `images/${name}/image.tar`), { revision: commit })
    write(root, `images/${name}/origine.json`, { repository: `registre.test/public/${name}`, tag: `v${V}`, digest, run: 'r_main' })
  }
  const run = (id, workflowName, event = 'push', category = 'delivery') => ({ run: { id, workflowName, event, category, status: 'passed', sha: commit }, units: [] })
  write(root, 'preuves/seve-proof.json', { sha: commit, runs: [run('r_gate', 'ci', 'land', 'untrusted'), run('r_main', 'main'), run('r_win', 'agent-windows'), run('r_mac', 'agent-macos'), run('r_apk', 'agent-android'), run('r_lin', 'agent-linux'), run('r_img', 'images')] })
})
after(() => rmSync(base, { recursive: true, force: true }))

/** Copie des pièces pour un test. */
function pieces (t) {
  const dir = mkdtempSync(join(base, 'p-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  cpSync(join(base, 'pieces'), dir, { recursive: true })
  return dir
}
const options = (extra = {}) => ({ version: V, commit, repo, retired: [], ...extra })
const refuses = (dir, pattern, extra) => assert.throws(() => assemble(dir, options(extra)), pattern)

test('paquet d\'essai : assemblé, vérifié, preuves absentes écrites comme absentes', (t) => {
  const dir = pieces(t)
  const { manifest, sums } = assemble(dir, options())
  assert.equal(manifest.status, 'trial_not_a_candidate')
  assert.equal(manifest.source_commit, commit)
  assert.deepEqual(manifest.build_runs.map((r) => `${r.id} ${r.category}`), ['r_gate untrusted', 'r_apk delivery', 'r_img delivery', 'r_lin delivery', 'r_mac delivery', 'r_main delivery', 'r_win delivery'])
  assert.deepEqual(manifest.build_inputs.map((f) => f.path), ['Cargo.lock', 'build/server/Dockerfile', 'pnpm-lock.yaml'])
  assert.deepEqual(manifest.gaps, ['13-manifeste-evaluation.json ne désigne pas ce commit et cette version comme candidat', 'SBOM de cette version absentes (méthode : 19-inventaire-et-sbom.md)', 'fournitures cryptographiques de cette version absentes (préparation : 04-mecanismes-cryptographiques.md)'])
  assert.match(manifest.notes.join('\n'), /a\.deb non signé/)
  assert.equal(archiveCommit(join(dir, 'sources/source.tar')), commit)
  // Empreinte et étiquette dans des champs séparés, jamais accolées ; aucune adresse à appeler.
  const text = readFileSync(join(dir, 'manifeste.json'), 'utf8') + readFileSync(join(dir, 'BORDEREAU.md'), 'utf8')
  assert.doesNotMatch(text, /:v[\d.]+@sha256/)
  assert.doesNotMatch(text, /https?:\/\//)
  const slip = readFileSync(join(dir, 'BORDEREAU.md'), 'utf8')
  assert.match(slip, /essai, pas un candidat/)
  assert.match(slip, /SBOM de cette version absentes/)
  assert.ok(slip.includes(sha(readFileSync(join(dir, 'manifeste.json')))))
  assert.deepEqual(verify(dir, { sums, retired: [] }), [])
  // Vérifiable sans cet outil.
  execFileSync('sha256sum', ['-c', '--quiet', 'SHA256SUMS'], { cwd: dir })
})

test('paquet assemblé : tout changement est vu', (t) => {
  const dir = pieces(t)
  const { sums } = assemble(dir, options())
  const altered = (change, pattern, expected = sums) => {
    const copy = mkdtempSync(join(base, 'c-'))
    cpSync(dir, copy, { recursive: true })
    change(copy)
    assert.match(verify(copy, { sums: expected, retired: [] }).join('\n'), pattern)
    rmSync(copy, { recursive: true, force: true })
  }
  const resum = (root, path) => {
    const lines = parseSums(readFileSync(join(root, 'SHA256SUMS'), 'utf8'))
    lines.set(path, sha(readFileSync(join(root, path))))
    writeFileSync(join(root, 'SHA256SUMS'), [...lines].map(([p, s]) => `${s}  ${p}\n`).join(''))
  }
  const exe = 'releases/agent-windows-x86_64/fichiers/rmm-agent.exe'
  altered((r) => appendFileSync(join(r, exe), 'x'), /rmm-agent\.exe : altéré/)
  altered((r) => rmSync(join(r, exe)), /rmm-agent\.exe : manquant/)
  altered((r) => write(r, 'sbom/nouveau.json', '{}'), /nouveau\.json : en trop/)
  altered((r) => symlinkSync('/etc/hostname', join(r, 'sbom')), /sbom : en trop/)
  // Fichier remplacé ET SHA256SUMS recalculé : l'empreinte reçue par un autre canal le dit tout de suite ;
  // sans elle, les autres pièces du paquet le contredisent encore.
  const forge = (path, change) => (r) => { change(r); resum(r, path) }
  const exeForged = forge(exe, (r) => appendFileSync(join(r, exe), 'x'))
  altered(exeForged, /^SHA256SUMS : empreinte [0-9a-f]{64}, [0-9a-f]{64} attendue$/)
  altered(exeForged, /rmm-agent\.exe : empreinte ou taille différente de la release/, null)
  altered(forge('manifeste.json', (r) => edit(r, 'manifeste.json', (m) => { m.gaps = [] })), /contenu différent de celui recalculé/, null)
  altered(forge('manifeste.json', (r) => edit(r, 'manifeste.json', (m) => { m.status = 'candidate' })), /statut « candidate » injustifié/, null)
  altered(forge('BORDEREAU.md', (r) => appendFileSync(join(r, 'BORDEREAU.md'), 'x')), /BORDEREAU\.md : différent/, null)
  assert.match(verify(dir, { sums: '0'.repeat(64), retired: [] }).join('\n'), /attendue/)
  assert.match(verify(dir, { sums, retired: [{ version: V, date: '2026-12-01', motif: 'régression', remplacee_par: null }] }).join('\n'), /retirée le 2026-12-01/)
})

test('refus : pièce d\'une autre version ou d\'un autre commit, fichier altéré, absent ou en trop', (t) => {
  const other = 'b'.repeat(40)
  const refused = (change, pattern, extra) => { const dir = pieces(t); change(dir); refuses(dir, pattern, extra); return dir }
  refused((r) => edit(r, 'releases/agent-macos/release.json', (o) => { o.sha = other }), /releases\/agent-macos : release/)
  refused((r) => edit(r, 'releases/agent-macos/release.json', (o) => { o.version = '1.2.4' }), /releases\/agent-macos : release/)
  refused((r) => write(r, 'releases/agent-linux/fichiers/a.deb', 'autre'), /a\.deb : empreinte ou taille différente/)
  refused((r) => rmSync(join(r, 'releases/agent-linux/fichiers/a.deb')), /a\.deb : fichier de la release absent/)
  refused((r) => write(r, 'releases/agent-linux/fichiers/b.deb', 'b'), /b\.deb : absent de la release/)
  refused((r) => write(r, 'ailleurs.txt', 'x'), /ailleurs\.txt : fichier inattendu/)
  refused(() => {}, /porte la version 1\.2\.3, pas 1\.2\.4/, { version: '1.2.4' })
  refused(() => {}, /retirée/, { retired: [{ version: V, date: '2026-12-01', motif: 'régression', remplacee_par: null }] })
  // Exe arm64 publié dans le canal x86_64 : dans le manifeste, mais pas celui du canal.
  refused((r) => {
    write(r, 'releases/agent-windows-x86_64/fichiers/rmm-agent.exe', 'exe arm')
    const manifest = readFileSync(join(r, 'releases/agent-windows-x86_64/fichiers/manifest.json'))
    const sums = `${sha('exe arm')}  rmm-agent.exe\n${sha(manifest)}  manifest.json\n`
    write(r, 'releases/agent-windows-x86_64/fichiers/SHA256SUMS', sums)
    edit(r, 'releases/agent-windows-x86_64/release.json', (o) => { for (const f of o.files) if (f.name !== 'manifest.json') { const c = f.name === 'SHA256SUMS' ? sums : 'exe arm'; f.sha256 = sha(c); f.bytes = c.length } })
  }, /x86_64-pc-windows-msvc\/rmm-agent\.exe du manifeste absent/)
  // Rien d'à moitié assemblé après un refus ; un paquet assemblé ne se réassemble pas.
  const dir = refused((r) => write(r, 'ailleurs.txt', 'x'), /inattendu/)
  assert.ok(!existsSync(join(dir, 'sources')) && !existsSync(join(dir, 'manifeste.json')) && existsSync(join(dir, 'releases')))
  rmSync(join(dir, 'ailleurs.txt'))
  assemble(dir, options())
  refuses(dir, /repartir d'un dossier neuf/)
  assert.ok(existsSync(join(dir, 'manifeste.json')))
})

/** Change le manifeste d'un canal, puis remet d'accord SHA256SUMS et la fiche de release. */
const unsign = (dir, channel, change) => {
  const path = `releases/${channel}/fichiers/manifest.json`
  edit(dir, path, change)
  const manifest = readFileSync(join(dir, path))
  const files = read(dir, `releases/${channel}/release.json`).files.filter((f) => f.name !== 'SHA256SUMS')
  for (const f of files) if (f.name === 'manifest.json') Object.assign(f, { bytes: manifest.length, sha256: sha(manifest) })
  const sums = files.map((f) => `${f.sha256}  ${f.name}\n`).join('')
  write(dir, `releases/${channel}/fichiers/SHA256SUMS`, sums)
  edit(dir, `releases/${channel}/release.json`, (o) => { o.files = [...files, { name: 'SHA256SUMS', bytes: sums.length, sha256: sha(sums) }] })
}

test('signature des mises à jour (ADR 0044) : vérifiée avec les clés des sources, absente ou non valable refusée', (t) => {
  const notes = assemble(pieces(t), options()).manifest.notes.join('\n')
  for (const file of [/agent-windows-x86_64 : rmm-agent\.exe/, /agent-windows-aarch64 : rmm-agent\.exe/, /agent-macos : rmm-agent/]) assert.match(notes, new RegExp(`${file.source}, signature de mise à jour valable`))
  const refused = (channel, change, pattern) => { const dir = pieces(t); unsign(dir, channel, change); refuses(dir, pattern) }
  refused('agent-windows-x86_64', (m) => { delete m.files[0].update_signatures }, /signature de mise à jour absente pour 1\.2\.3 windows\/x86_64/)
  refused('agent-windows-x86_64', (m) => { m.files[0].update_signatures = signed('exe x64', ['windows/x86_64'], '1.2.2') }, /signature de mise à jour non valable/)
  refused('agent-macos', (m) => { delete m.files[1].update_signatures['macos/aarch64'] }, /absente pour 1\.2\.3 macos\/aarch64/)
  // Binaire Linux nu : non signé par le système, sa signature de mise à jour est exigée quand même.
  const linux = (update_signatures) => {
    const dir = pieces(t)
    const manifest = { version: V, commit, signed: false, files: [{ name: 'rmm-agent', path: 'bin/x86_64-unknown-linux-gnu/rmm-agent', kind: 'binary', arch: 'x86_64', sha256: sha('nu'), signed: false, update_signatures }] }
    release(dir, 'agent-linux-bin-x86_64', 'r_lin', 'agent-linux', { 'rmm-agent': 'nu', 'manifest.json': JSON.stringify(manifest) })
    return dir
  }
  refuses(linux(undefined), /signature de mise à jour absente pour 1\.2\.3 linux\/x86_64/)
  assert.match(assemble(linux(signed('nu', ['linux/x86_64'])), options()).manifest.notes.join('\n'), /agent-linux-bin-x86_64 : rmm-agent, signature de mise à jour valable/)
})

test('signature des mises à jour : sources sans fichier de clés, absence écrite, signature sans clé refusée', (t) => {
  const old = mkdtempSync(join(base, 'ancien-'))
  cpSync(repo, old, { recursive: true })
  const git = (...args) => execFileSync('git', ['-C', old, '-c', 'user.name=essai', '-c', 'user.email=essai@example.invalid', '-c', 'commit.gpgsign=false', ...args])
  git('rm', '-q', KEYS_FILE)
  git('commit', '-qm', 'sans clés')
  const dir = pieces(t)
  mkdirSync(join(dir, 'sources'))
  git('archive', '--format=tar', '--prefix=source/', '-o', join(dir, 'sources/source.tar'), 'HEAD')
  const look = () => describe(dir, { version: V, commit })
  assert.match(look().errors.join('\n'), /agent-windows-x86_64 : rmm-agent\.exe porte une signature de mise à jour, sources sans/)
  for (const channel of ['agent-windows-x86_64', 'agent-windows-aarch64', 'agent-macos']) unsign(dir, channel, (m) => { for (const f of m.files) delete f.update_signatures })
  const { errors, content } = look()
  assert.doesNotMatch(errors.join('\n'), /signature de mise à jour/)
  assert.match(content.notes.join('\n'), /agent-macos : rmm-agent sans signature de mise à jour/)
})

test('refus : agent Windows ou Android sans sa signature ; macOS non signé : écrit comme absent', (t) => {
  const windows = pieces(t)
  unsign(windows, 'agent-windows-x86_64', (m) => { m.signed = false; m.signing = 'none'; for (const f of m.files) f.signed = false })
  refuses(windows, /rmm-agent\.exe non signé par Azure/)
  const android = pieces(t)
  unsign(android, 'agent-android', (m) => { m.files[0].signing = 'debug' })
  refuses(android, /non signé par la clé de production/)
  const macos = pieces(t)
  unsign(macos, 'agent-macos', (m) => { m.signed = false; m.signing = 'none'; for (const f of m.files) f.signed = false })
  assert.match(assemble(macos, options()).manifest.gaps.join('\n'), /agent-macos : rmm-agent non signé par le certificat interne/)
})

test('runs : absent du certificat = manque ; autre commit, échec, non `delivery` ou autre workflow = refus', (t) => {
  const proof = 'preuves/seve-proof.json'
  const at = (o, id) => o.runs.find((r) => r.run.id === id).run
  const change = (fn) => { const dir = pieces(t); edit(dir, proof, fn); return dir }
  const gaps = (dir) => assemble(dir, options()).manifest.gaps.join('\n')
  assert.match(gaps(change((o) => { o.runs = o.runs.filter((r) => r.run.id !== 'r_win') })), /run r_win absent du certificat/)
  assert.match(gaps(change((o) => { at(o, 'r_gate').status = 'failed' })), /aucune vérification avant intégration/)
  const none = pieces(t)
  rmSync(join(none, 'preuves'), { recursive: true })
  assert.match(gaps(none), /certificat Sève du commit absent/)
  refuses(change((o) => { at(o, 'r_win').category = 'untrusted' }), /run r_win/)
  refuses(change((o) => { at(o, 'r_mac').status = 'failed' }), /run r_mac/)
  refuses(change((o) => { at(o, 'r_apk').sha = 'b'.repeat(40) }), /run r_apk/)
  refuses(change((o) => { at(o, 'r_main').workflowName = 'images' }), /run r_main/)
  refuses(change((o) => { o.sha = 'b'.repeat(40) }), /certificat du commit/)
})

test('images : empreinte, étiquette, plateforme, commit et blobs contrôlés', (t) => {
  const origin = 'images/rmm-caddy/origine.json'
  const image = (dir, spec) => { const digest = oci(join(dir, 'images/rmm-caddy/image.tar'), spec); edit(dir, origin, (o) => { o.digest = digest }) }
  const change = (fn) => { const dir = pieces(t); fn(dir); return dir }
  refuses(change((d) => edit(d, origin, (o) => { o.digest = `sha256:${'0'.repeat(64)}` })), /dans l'archive/)
  refuses(change((d) => edit(d, origin, (o) => { o.tag = 'latest' })), /étiquette latest/)
  refuses(change((d) => edit(d, origin, (o) => { o.repository += `:v${V}` })), /ni étiquette ni empreinte/)
  refuses(change((d) => image(d, { revision: 'b'.repeat(40) })), /image construite sur bbbb/)
  refuses(change((d) => image(d, { revision: commit, architecture: 'arm64' })), /plateforme linux\/arm64 inattendue/)
  refuses(change((d) => image(d, { revision: commit, corrupt: true })), /absent ou altéré/)
  // Image sans label de commit (rmm-caddy jusqu'à la 0.17.21) ou sans run : écrit comme absent, pas inventé.
  assert.match(assemble(change((d) => image(d, {})), options()).manifest.gaps.join('\n'), /rmm-caddy : commit absent de l'image/)
  assert.match(assemble(change((d) => edit(d, origin, (o) => { delete o.run })), options()).manifest.gaps.join('\n'), /rmm-caddy : run de publication non indiqué/)
  assert.match(assemble(change((d) => rmSync(join(d, 'images/rmm-caddy'), { recursive: true })), options()).manifest.gaps.join('\n'), /images\/rmm-caddy absent/)
  assert.equal(inspectOci(join(base, 'server.tar')).platforms[0].revision, commit)
})

test('candidat : refusé tant qu\'il manque une pièce, accepté une fois le dossier gelé sur ce commit', (t) => {
  refuses(pieces(t), /refusé comme candidat[\s\S]*SBOM[\s\S]*fournitures cryptographiques/, { candidate: true })
  const git = (...args) => execFileSync('git', ['-C', repo, '-c', 'user.name=essai', '-c', 'user.email=essai@example.invalid', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' }).trim()
  edit(repo, 'docs/certification/cspn/13-manifeste-evaluation.json', (o) => { o.candidate = { version: V, source_commit: commit } })
  git('commit', '-qam', 'gel')
  const documents = git('rev-parse', 'HEAD')
  const dir = pieces(t)
  write(dir, 'sbom/serveur.json', '{}')
  write(dir, 'crypto/inventaire.md', 'x')
  const { manifest, sums } = assemble(dir, options({ candidate: true, documents }))
  assert.equal(manifest.status, 'candidate')
  assert.deepEqual([manifest.source_commit, manifest.documents_commit, manifest.gaps], [commit, documents, []])
  assert.deepEqual(verify(dir, { sums, retired: [] }), [])
})

test('signatures : refaites avec les outils présents ; outil absent = non vérifiée, jamais vérifiée', (t) => {
  const dir = pieces(t)
  assemble(dir, options())
  const status = (env) => Object.fromEntries(checkSignatures(dir, { env, retired: [] }).map((r) => [r.path.split('/').slice(1).join('/').replace('fichiers/', ''), r.status]))
  // PATH réduit aux outils de base, sans osslsigncode, rcodesign ni apksigner.
  const bin = mkdtempSync(join(base, 'bin-'))
  for (const tool of ['sh', 'cat', 'grep', 'sed', 'tr', 'awk', 'head', 'tail', 'cut', 'mktemp', 'rm', 'dirname', 'openssl', 'sha256sum']) {
    const found = spawnSync('sh', ['-c', 'command -v "$1"', 'sh', tool], { encoding: 'utf8' }).stdout.trim()
    if (found.startsWith('/')) symlinkSync(found, join(bin, tool))
  }
  const env = { PATH: bin }
  assert.deepEqual(status(env), {
    'agent-android/rmm-agent-1.2.3.apk': 'not_checked',
    'agent-linux/a.deb': 'unsigned',
    'agent-macos/rmm-agent': 'not_checked',
    'agent-macos/rmm-agent-macos-1.2.3.tar.gz': 'not_checked',
    'agent-windows-aarch64/rmm-agent.exe': 'not_checked',
    'agent-windows-x86_64/rmm-agent.exe': 'not_checked',
  })
  const fake = (name, body) => { writeFileSync(join(bin, name), `#!/bin/sh\n${body}\n`); chmodSync(join(bin, name), 0o755) }
  const cert = readFileSync(new URL('../../build/agent-android/signing-cert.sha256', import.meta.url), 'utf8').split('\n').find((l) => /^[0-9a-f]{64}$/.test(l))
  fake('apksigner', `echo "Signer #1 certificate SHA-256 digest: ${cert}"`)
  fake('osslsigncode', 'exit 1')
  fake('rcodesign', 'exit 1')
  const refused = status(env)
  assert.equal(refused['agent-android/rmm-agent-1.2.3.apk'], 'verified')
  assert.equal(refused['agent-windows-x86_64/rmm-agent.exe'], 'refused')
  assert.equal(refused['agent-macos/rmm-agent'], 'refused')
  fake('apksigner', `echo "Signer #1 certificate SHA-256 digest: ${'0'.repeat(64)}"`)
  assert.equal(status(env)['agent-android/rmm-agent-1.2.3.apk'], 'refused')
})

test('signatures : paquet modifié refusé avant tout outil ; nom forgé jamais passé à tar comme option', (t) => {
  const altered = pieces(t)
  assemble(altered, options())
  appendFileSync(join(altered, 'releases/agent-macos/fichiers/rmm-agent'), 'x')
  assert.throws(() => checkSignatures(altered, { retired: [] }), /signatures non contrôlées[\s\S]*rmm-agent : altéré/)

  // Paquet entier et cohérent, mais dont une archive macOS porte un nom d'option de tar.
  const dir = pieces(t)
  const name = '--checkpoint-action=exec=false.tar.gz'
  const channel = 'releases/agent-macos'
  edit(dir, `${channel}/fichiers/manifest.json`, (m) => { m.files.push({ name, path: `archives/${name}`, kind: 'archive', arch: 'x86_64', sha256: sha('piège'), signed: true }) })
  write(dir, `${channel}/fichiers/${name}`, 'piège')
  const files = [...read(dir, `${channel}/release.json`).files.map((f) => f.name).filter((n) => n !== 'SHA256SUMS'), name]
    .map((n) => ({ name: n, content: readFileSync(join(dir, channel, 'fichiers', n)) }))
  const sums = files.map((f) => `${sha(f.content)}  ${f.name}\n`).join('')
  write(dir, `${channel}/fichiers/SHA256SUMS`, sums)
  edit(dir, `${channel}/release.json`, (o) => { o.files = [...files, { name: 'SHA256SUMS', content: Buffer.from(sums) }].map((f) => ({ name: f.name, bytes: f.content.length, sha256: sha(f.content) })) })
  assemble(dir, options())
  const forged = checkSignatures(dir, { retired: [] }).find((r) => r.path.endsWith(name))
  assert.deepEqual([forged.status, forged.detail], ['refused', "nom d'archive macOS invalide"])
})

test('ligne de commande : options inconnues, sans valeur ou d\'une autre commande refusées', () => {
  assert.deepEqual(parseArgs(['assembler', 'd', '--version', V, '--commit', 'x', '--candidat']), { command: 'assembler', root: 'd', options: { version: V, commit: 'x', candidate: true } })
  for (const bad of [[], ['publier', 'd'], ['assembler'], ['verifier', 'd', '--version', V], ['assembler', 'd', '--version'], ['verifier', 'd', '--empreinte', 'abc']]) assert.throws(() => parseArgs(bad))
})
