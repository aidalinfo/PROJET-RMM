// Tests de tools/cspn/preuves.mjs (job `dossier-cspn` de .seve/workflows/checks.yml, issue #78) : lecture des
// journaux et composition d'une fiche, sur des sorties d'essai. Aucun appel au serveur.
//
//   node --test tools/cspn/preuves.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PROOFS } from './couverture.mjs'
import { commands, compose, resultIn, rustResults, verifyOriginals } from './preuves.mjs'

const SHA = 'c'.repeat(40)
const BASE = 'b'.repeat(40)
const ORIGIN = 'a'.repeat(40)
const sha256 = (text) => createHash('sha256').update(text).digest('hex')

const STDERR = `    Finished \`test\` profile in 1.0s
     Running unittests src/lib.rs (target/debug/deps/rmm_server_core-0123456789abcdef)
     Running tests/c3.rs (target/debug/deps/c3-0123456789abcdef)
   Doc-tests rmm_server_core
`
const STDOUT = `seve : étape « Tests Rust »

running 3 tests
test files::tests::refuse ... ok
test audit::tests::refuse ... FAILED
test lit_la_base ... ignored, base requise

test result: FAILED. 2 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s

running 2 tests
test etancheite ... mesure affichée : 12
ok
test bavard ... une ligne sans fin de résultat

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
`
const own = (more) => ({ text: '', rust: [], command: null, ...more })

test('Rust : chaque test est rattaché à son crate et à son fichier, sortie affichée comprise', () => {
  const rust = rustResults(STDOUT, STDERR)
  const result = (ref) => resultIn(ref, own({ rust }))
  assert.deepEqual(result('crates/server-core/src/files/mod.rs::refuse'), { result: 'passed' })
  assert.deepEqual(result('crates/server-core/src/audit.rs::refuse'), { result: 'failed' })
  assert.deepEqual(result('crates/server-core/tests/c3.rs::etancheite'), { result: 'passed' })
  assert.deepEqual(result('crates/server-core/tests/c3.rs::bavard'), { result: 'passed' })
  assert.equal(result('crates/server-core/src/lib.rs::lit_la_base'), null, 'ignoré : pas un résultat')
  assert.equal(result('crates/server-api/tests/c3.rs::etancheite'), null, 'même fichier, autre crate')
  assert.throws(() => result('crates/server-core/src/lib.rs::refuse'), /plusieurs tests de ce nom/)
})

test('Rust : un journal dont les séries ne correspondent pas aux binaires est refusé', () => {
  assert.throws(() => rustResults(STDOUT, STDERR.replace(/^ *Doc-tests.*\n/m, '')), /2 binaires annoncés, 3 séries/)
})

test('étape relancée : échec puis réussite est instable, deux échecs restent un échec', () => {
  const twice = (second) => rustResults(`${STDOUT}${second}`, `${STDERR}${STDERR}`)
  const ref = 'crates/server-core/src/audit.rs::refuse'
  assert.deepEqual(resultIn(ref, own({ rust: twice(STDOUT) })), { result: 'failed' })
  assert.deepEqual(resultIn(ref, own({ rust: twice(STDOUT.replace('... FAILED', '... ok')) })), { result: 'unstable' })
})

test('console, node et shell : résultat exact, rien de deviné', () => {
  const text = ` ✓ |unit| tests/unit/a.spec.ts (3 tests) 12ms
 ✓ tests/unit/b.spec.ts (3 tests | 1 skipped) 12ms
 ❯ tests/unit/c.spec.ts (3 tests | 1 failed) 12ms
✔ archive altérée : refusée (1.2ms)
✖ archive absente : refusée (1.2ms)
ok 4 - octet altéré : refusé
`
  const result = (ref, command) => resultIn(ref, own({ text, command }))
  assert.deepEqual(result('apps/console/tests/unit/a.spec.ts::x'), { result: 'passed', scope: 'file' })
  assert.deepEqual(result('apps/console/tests/unit/b.spec.ts::x'), { result: 'unknown', scope: 'file' })
  assert.deepEqual(result('apps/console/tests/unit/c.spec.ts::x'), { result: 'failed', scope: 'file' })
  assert.equal(result('apps/console/tests/unit/d.spec.ts::x'), null)
  const node = 'node --test tools/a.test.mjs'
  assert.deepEqual(result('tools/a.test.mjs::archive altérée : refusée', node), { result: 'passed' })
  assert.deepEqual(result('tools/a.test.mjs::archive absente : refusée', node), { result: 'failed' })
  assert.equal(result('tools/a.test.mjs::archive altérée', node), null)
  assert.equal(result('tools/b.test.mjs::archive altérée : refusée', node), null, 'autre fichier')
  assert.deepEqual(result('deploy/backup/tests/ci.sh::octet altéré : refusé', 'sh deploy/backup/tests/ci.sh'), { result: 'passed' })
  assert.equal(result('deploy/backup/tests/ci.sh::octet', 'sh deploy/backup/tests/ci.sh'), null)
})

const WORKFLOW = `jobs:
  rust:
    steps:
      - name: Tests Rust
        inputs: ['crates/**']
        run: cargo test --locked
      - name: 'Audit'
        cache: false
        run: |
          set -eu
          audit
`
const REF = 'crates/server-core/tests/c3.rs::etancheite'
const REGISTRY = { functions: [], cases: [{ tests: [REF], external_steps: ['Audit'] }] }

/** Serveur d'essai : un run dont les tests viennent du cache et dont l'audit a été joué. */
function server (event = 'land') {
  const units = [
    { name: 'Tests Rust', key: '1', status: 'proven', fingerprint: 'f'.repeat(64), provenBy: 'j_origine' },
    { name: 'Audit', key: '2', status: 'passed', fingerprint: null, provenBy: null },
    { name: 'Autre', key: '3', status: 'passed', fingerprint: null, provenBy: null },
  ]
  const run = { id: 'r_essai00000', workflowPath: '.seve/workflows/ci.yml', event, attempt: 1, sha: SHA, status: 'passed', createdBy: 'personne', startedAt: '2026-12-25T09:00:00Z', finishedAt: '2026-12-25T10:00:00Z', jobs: [{ id: 'j_courant', ciJob: 'checks / rust', daemonId: 'machine-interne', runsOn: ['linux'], baseSha: BASE, units }] }
  const asked = []
  return {
    asked,
    seve: (args) => {
      const out = { 'ci view r_essai00000 --json': JSON.stringify(run), 'ci view r_origine000 --json': JSON.stringify({ sha: ORIGIN, finishedAt: '2026-12-20T10:00:00Z' }), 'ci view r_essai00000': '  = checks / rust · Tests Rust  prouvée par j_origine (run r_origine000, snapshot)\n' }[args.join(' ')]
      if (out !== undefined) return { stdout: out, stderr: '' }
      return args[1] === 'j_origine' ? { stdout: STDOUT, stderr: STDERR } : { stdout: 'seve : étape « Audit »\naucun avis\n', stderr: '' }
    },
    show: (commit) => { asked.push(commit); return { text: WORKFLOW, commit } },
  }
}

test('fiche : commit, commandes, empreintes, et origine réelle d\'un résultat repris du cache', () => {
  const { proof, logs } = compose('r_essai00000', REGISTRY, server())
  assert.equal(proof.commit, SHA)
  assert.deepEqual(proof.tests, { [REF]: { result: 'passed', step: 0 } })
  assert.deepEqual(proof.steps.map((s) => [s.name, s.command, s.status]), [['Tests Rust', 'cargo test --locked', 'proven'], ['Audit', 'bloc de commandes (voir le workflow à ce commit)', 'passed']])
  assert.deepEqual(proof.steps[0].origin, { job: 'j_origine', run: 'r_origine000', commit: ORIGIN, finished_at: '2026-12-20T10:00:00Z' })
  assert.equal(proof.logs.j_origine.stdout.sha256, sha256(STDOUT))
  assert.equal(logs.get('j_origine').stdout, STDOUT)
  assert.doesNotMatch(JSON.stringify(proof), /machine-interne|personne/)
})

test('fiche : une gate d\'intégration lit ses commandes dans la branche cible, un run de tâche dans son commit', () => {
  for (const [event, commit] of [['land', BASE], ['snapshot', SHA]]) {
    const fake = server(event)
    assert.equal(compose('r_essai00000', REGISTRY, fake).proof.commands_from.commit, commit)
    assert.deepEqual(fake.asked, [commit])
  }
})

test('fiche limitée à des tests nommés : eux seuls, et cités par le registre', () => {
  const { proof } = compose('r_essai00000', REGISTRY, server(), [REF])
  assert.deepEqual(proof.steps.map((s) => s.name), ['Tests Rust'])
  assert.throws(() => compose('r_essai00000', REGISTRY, server(), ['a.rs::inconnu']), /non cité par le registre/)
  assert.throws(() => compose('--json', REGISTRY, server()), /identifiant de run invalide/)
})

test('commands : nom entre apostrophes et bloc multiligne', () => {
  assert.deepEqual(commands(WORKFLOW), { 'Tests Rust': 'cargo test --locked', Audit: 'bloc de commandes (voir le workflow à ce commit)' })
})

test('originaux : hors du dépôt, présents et conformes à la fiche', (t) => {
  const base = mkdtempSync(join(tmpdir(), 'rmm-preuves-'))
  t.after(() => rmSync(base, { recursive: true, force: true }))
  const [root, kept] = [join(base, 'depot'), join(base, 'originaux')]
  mkdirSync(join(root, PROOFS), { recursive: true })
  mkdirSync(kept)
  const { proof } = compose('r_essai00000', REGISTRY, server(), [REF])
  writeFileSync(join(root, PROOFS, 'r_essai00000.json'), JSON.stringify(proof))
  assert.deepEqual(verifyOriginals(root, kept), ['r_essai00000 : j_origine.stdout.log absent', 'r_essai00000 : j_origine.stderr.log absent'])
  writeFileSync(join(kept, 'j_origine.stdout.log'), STDOUT)
  writeFileSync(join(kept, 'j_origine.stderr.log'), STDERR)
  assert.deepEqual(verifyOriginals(root, kept), [])
  writeFileSync(join(kept, 'j_origine.stdout.log'), `${STDOUT} `)
  assert.deepEqual(verifyOriginals(root, kept), ['r_essai00000 : j_origine.stdout.log différent de la fiche'])
  for (const inside of [root, join(root, 'originaux')]) assert.throws(() => verifyOriginals(root, inside), /dans le dépôt/)
})
