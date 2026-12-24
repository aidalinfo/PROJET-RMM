// Tests de tools/release/version.mjs (job `version` de .seve/workflows/checks.yml), sur des copies
// temporaires des fichiers versionnés du dépôt : --check vert sur l'arbre, rouge pour chaque fichier
// désaligné ; montée complète ; refus d'une version invalide, égale ou inférieure.
//
//   node --test tools/release/version.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { cpSync, existsSync, mkdtempSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { tmpdir } from 'node:os'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { check, bump, compareSemver, locations, VersionError } from './version.mjs'

const repo = fileURLToPath(new URL('../..', import.meta.url))
const script = fileURLToPath(new URL('./version.mjs', import.meta.url))

/** Copie dans un dossier temporaire tous les fichiers que le script lit. */
function copy (t) {
  const root = mkdtempSync(join(tmpdir(), 'rmm-version-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const files = locations(repo).map((l) => l.file.slice(repo.length))
  for (const name of readdirSync(join(repo, 'crates'))) {
    if (existsSync(join(repo, 'crates', name, 'Cargo.toml'))) files.push(`crates/${name}/Cargo.toml`)
  }
  for (const rel of files) {
    mkdirSync(dirname(join(root, rel)), { recursive: true })
    cpSync(join(repo, rel), join(root, rel))
  }
  // La landing entière : le générateur et les pages qu'il réécrit.
  cpSync(join(repo, 'apps/landing'), join(root, 'apps/landing'), {
    recursive: true,
    filter: (source) => !source.endsWith('node_modules'),
  })
  // Seul fichier que le générateur lit hors de la landing : les preuves des comparatifs (site/vs.mjs).
  cpSync(join(repo, 'docs/preuves/comparatifs'), join(root, 'docs/preuves/comparatifs'), {
    recursive: true,
    filter: (source) => statSync(source).isDirectory() || source.endsWith('.md'),
  })
  return root
}

const edit = (root, rel, fn) => writeFileSync(join(root, rel), fn(readFileSync(join(root, rel), 'utf8')))
const run = (...args) => spawnSync(process.execPath, [script, ...args], { encoding: 'utf8' })
const current = JSON.parse(readFileSync(join(repo, 'apps/console/package.json'), 'utf8')).version

test('--check est vert sur l\'arbre du dépôt', () => {
  const res = run('--check')
  assert.equal(res.status, 0, res.stderr)
  assert.match(res.stdout, new RegExp(`version ${current.replaceAll('.', '\\.')} : cohérente`))
})

const misalignments = [
  ['apps/console/package.json (source seule)', 'apps/console/package.json', (s) => s.replace(`"version": "${current}"`, '"version": "9.9.9"'), /attendu 9\.9\.9/],
  ['packages/shared/package.json', 'packages/shared/package.json', (s) => s.replace(`"version": "${current}"`, '"version": "9.9.9"'), /packages\/shared\/package\.json : version = 9\.9\.9/],
  ['Cargo.toml', 'Cargo.toml', (s) => s.replace(/^version = "[^"]*"/m, 'version = "9.9.9"'), /Cargo\.toml : \[workspace\.package\] version = 9\.9\.9/],
  ['Cargo.lock (un paquet rmm-*)', 'Cargo.lock', (s) => s.replace(/(name = "rmm-protocol"\nversion = ")[^"]*/, '$19.9.9'), /Cargo\.lock : paquets rmm-\* du workspace = .*rmm-protocol=9\.9\.9/],
  ['openapi.json', 'packages/api-client/openapi.json', (s) => s.replace(`"version": "${current}"`, '"version": "9.9.9"'), /openapi\.json : info\.version = 9\.9\.9/],
  ['crate à version propre', 'crates/protocol/Cargo.toml', (s) => s.replace('version.workspace = true', 'version = "9.9.9"'), /crates\/protocol\/Cargo\.toml : version propre/],
]

for (const [name, rel, fn, message] of misalignments) {
  test(`--check est rouge si ${name} diverge, et dit la commande à lancer`, (t) => {
    const root = copy(t)
    edit(root, rel, fn)
    assert.equal(check(root).errors.length > 0, true)
    const res = run('--root', root, '--check')
    assert.equal(res.status, 1)
    assert.match(res.stderr, message)
    assert.match(res.stderr, /node tools\/release\/version\.mjs <nouvelle version>/)
  })
}

test('une montée réécrit chaque endroit, et seulement la version', (t) => {
  const root = copy(t)
  const before = Object.fromEntries(locations(root).map((l) => [l.file, readFileSync(l.file, 'utf8')]))
  const res = run('--root', root, '1.2.3-rc.1')
  assert.equal(res.status, 0, res.stderr)
  assert.match(res.stdout, new RegExp(`version ${current.replaceAll('.', '\\.')} -> 1\\.2\\.3-rc\\.1`))
  for (const rel of ['apps/console/package.json', 'Cargo.toml', 'Cargo.lock', 'packages/api-client/openapi.json']) {
    assert.match(res.stdout, new RegExp(`^  ${rel.replaceAll('.', '\\.')}$`, 'm'))
  }
  assert.deepEqual(check(root), { version: '1.2.3-rc.1', errors: [] })
  for (const [file, text] of Object.entries(before)) {
    const after = readFileSync(file, 'utf8')
    // Seules changent les lignes qui portaient la version.
    const a = text.split('\n')
    const b = after.split('\n')
    assert.equal(b.length, a.length, file)
    for (let i = 0; i < a.length; i++) {
      if (a[i] !== b[i]) assert.equal(a[i].replace(current, '1.2.3-rc.1'), b[i], `${file}:${i + 1}`)
    }
  }
  // Les dépendances du registre ne sont pas touchées.
  const lock = readFileSync(join(root, 'Cargo.lock'), 'utf8')
  assert.equal(lock.split('version = "1.2.3-rc.1"').length - 1, lock.match(/^name = "rmm-/gm).length)
})

test('refuse une version non SemVer, égale ou inférieure, sans rien écrire', (t) => {
  const root = copy(t)
  const snapshot = () => locations(root).map((l) => readFileSync(l.file, 'utf8'))
  const before = snapshot()
  for (const bad of ['1.2', 'v1.2.3', '01.2.3', '1.2.3-', 'latest', current, '0.0.1']) {
    const res = run('--root', root, bad)
    assert.equal(res.status, 1, `${bad} accepté`)
    assert.match(res.stderr, /version : /)
  }
  assert.throws(() => bump(root, '0.0.9'), VersionError)
  assert.deepEqual(snapshot(), before)
})

test('refuse de monter un dépôt déjà incohérent', (t) => {
  const root = copy(t)
  edit(root, 'Cargo.toml', (s) => s.replace(/^version = "[^"]*"/m, 'version = "9.9.9"'))
  assert.throws(() => bump(root, '10.0.0'), /déjà incohérent/)
})

test('ordre SemVer, pré-versions comprises', () => {
  const ordered = ['0.1.0', '0.1.1-alpha', '0.1.1-alpha.1', '0.1.1-alpha.beta', '0.1.1-beta.2', '0.1.1-beta.11', '0.1.1-rc.1', '0.1.1', '0.2.0', '1.0.0']
  for (let i = 1; i < ordered.length; i++) {
    assert.ok(compareSemver(ordered[i - 1], ordered[i]) < 0, `${ordered[i - 1]} < ${ordered[i]}`)
    assert.ok(compareSemver(ordered[i], ordered[i - 1]) > 0)
  }
  assert.equal(compareSemver('1.2.3', '1.2.3'), 0)
})

const INSTALL_PAGE = 'apps/landing/documentation/installation/index.html'
const AGENT_PAGE = 'apps/landing/documentation/ajouter-un-appareil/windows/index.html'

test('une montée régénère les pages du site : version du serveur suivie, version des agents inchangée', (t) => {
  const root = copy(t)
  const agentLinks = (html) => [...new Set(html.match(/\/releases\/\d+\.\d+\.\d+/g))]
  const agents = agentLinks(readFileSync(join(root, AGENT_PAGE), 'utf8'))
  assert.equal(agents.length, 1)
  const res = run('--root', root, '99.0.0')
  assert.equal(res.status, 0, res.stderr)
  assert.match(res.stdout, new RegExp(`^  ${INSTALL_PAGE}$`, 'm'))
  const install = readFileSync(join(root, INSTALL_PAGE), 'utf8')
  assert.ok(install.includes('v99.0.0'), 'tag du serveur')
  assert.ok(!install.includes(`v${current}`), 'ancienne version restée')
  assert.deepEqual(agentLinks(readFileSync(join(root, AGENT_PAGE), 'utf8')), agents)
  assert.equal(run('--root', root, '--check').status, 0)
})

test('--check est rouge si une page du site est en retard, et dit la commande à lancer', (t) => {
  const root = copy(t)
  edit(root, INSTALL_PAGE, (s) => s.replaceAll(`v${current}`, 'v0.0.1'))
  const res = run('--root', root, '--check')
  assert.equal(res.status, 1)
  assert.match(res.stderr, /pages en retard \(documentation\/installation\/index\.html\)/)
  assert.match(res.stderr, /node apps\/landing\/site\/generer\.mjs/)
})
