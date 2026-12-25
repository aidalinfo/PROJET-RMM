// Tests de tools/cspn/couverture.mjs (job `dossier-cspn` de .seve/workflows/checks.yml, issue #78) : un dossier
// d'essai où tout est prouvé sur un candidat passe la revue de gel ; chaque preuve retirée la fait échouer.
//
//   node --test tools/cspn/couverture.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { checkCoverage, COVERAGE, freezeReview, loadRegistry, missingTest, PROOFS, refreshCoverage, REGISTRY } from './couverture.mjs'

const repo = fileURLToPath(new URL('../..', import.meta.url))
const DOSSIER = dirname(REGISTRY)
const MANIFEST = `${DOSSIER}/13-manifeste-evaluation.json`
const COMMIT = 'c'.repeat(40)
const OLD = 'a'.repeat(40)
const HASH = '1'.repeat(64)
const YES = 'crates/x/tests/acces.rs::le_compte_admis_entre'
const NO = 'crates/x/tests/acces.rs::le_compte_retire_est_refuse'

const write = (root, path, content) => {
  mkdirSync(dirname(join(root, path)), { recursive: true })
  writeFileSync(join(root, path), typeof content === 'string' ? content : `${JSON.stringify(content, null, 2)}\n`)
}
const json = (root, path) => JSON.parse(readFileSync(join(root, path), 'utf8'))
const edit = (root, path, change) => { const value = json(root, path); change(value); write(root, path, value) }

const run = (id, commit, more = {}) => ({
  schema_version: 1, type: 'seve_run', id, commit, finished_at: '2026-12-25T10:00:00.000Z',
  logs: { j_1: { stdout: { sha256: HASH, bytes: 1 } } },
  steps: [{ name: 'Tests', status: 'passed', log: 'j_1', origin: null }, { name: 'Audit', status: 'passed', log: 'j_1', origin: null }],
  tests: { [YES]: { result: 'passed', step: 0 }, [NO]: { result: 'passed', step: 0 } },
  ...more,
})
const recipe = (more = {}) => ({
  schema_version: 1, type: 'recipe', id: 'rec-test-02', case: 'TEST-02', commit: COMMIT, date: '2026-12-25', platform: 'windows_x86_64', os: 'Windows 11 24H2',
  configuration: 'profil', executed_by: 'équipe produit', performed_by: 'editor', preconditions: 'poste vierge', method: 'étapes', expected: 'refus', observed: 'refus', verdict: 'passed',
  artifacts: [{ name: 'agent.exe', sha256: HASH }], originals: [{ name: 'releve.txt', sha256: HASH }], ...more,
})
const open = { result: 'not_executed', evidence: [] }

/** Dossier d'essai entièrement prouvé : une fonction revendiquée, une exclue, un essai de chaque nature. */
function dossier (t) {
  const root = mkdtempSync(join(tmpdir(), 'rmm-couverture-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  write(root, 'crates/x/tests/acces.rs', '#[test]\nfn le_compte_admis_entre() {}\n\n#[tokio::test(flavor = "multi_thread")]\n#[ignore = "base"]\nasync fn le_compte_retire_est_refuse() {}\n\nfn aide() {}\n')
  write(root, `${DOSSIER}/02-cible-de-securite.md`, '### FS-01 — Accès\n\n### FS-02 — Option\n')
  write(root, `${DOSSIER}/08-plan-evaluation-et-recette.md`, '| TEST-01 | a |\n| TEST-02 | b |\n| TEST-03 | c |\n')
  write(root, COVERAGE, '# 20\n')
  write(root, REGISTRY, {
    functions: [{ id: 'FS-01', claimed: true, accept: [YES], refuse: [NO] }, { id: 'FS-02', claimed: false, reason: 'Hors profil.', accept: [], refuse: [] }],
    cases: [
      { id: 'TEST-01', class: 'existing_test', functions: ['FS-01'], tests: [YES, NO], external_steps: ['Audit'], blocked_by: [], candidate: { result: 'passed', evidence: ['r_candidat1'] }, independent: open },
      { id: 'TEST-02', class: 'system_recipe', functions: ['FS-01'], tests: [], platforms: ['windows_x86_64'], missing: 'Poste réel.', blocked_by: [], candidate: { result: 'passed', evidence: ['rec-test-02'] }, independent: open },
      { id: 'TEST-03', class: 'cesti', functions: ['FS-01'], tests: [], missing: 'Après le gel.', blocked_by: [], candidate: open, independent: open },
    ],
  })
  write(root, `${PROOFS}/r_candidat1.json`, run('r_candidat1', COMMIT))
  write(root, `${PROOFS}/rec-test-02.json`, recipe())
  write(root, MANIFEST, { candidate: { source_commit: COMMIT, freeze_date: '2026-12-25', artifacts: [{ name: 'agent.exe', sha256: HASH }] }, evaluation_tests: { cases: ['TEST-01', 'TEST-02', 'TEST-03'].map((id) => ({ id })) } })
  refresh(root)
  return root
}
const refresh = (root) => { const manifest = json(root, MANIFEST); refreshCoverage(root, manifest); write(root, MANIFEST, manifest) }
const check = (root) => { const errors = []; checkCoverage(root, json(root, MANIFEST), errors); return errors }
const testCase = (root, id, change) => edit(root, REGISTRY, (r) => change(r.cases.find((c) => c.id === id)))
const proof = (root, change) => edit(root, `${PROOFS}/r_candidat1.json`, change)

test('dossier entièrement prouvé sur le candidat : contrôle et revue de gel passent', (t) => {
  const root = dossier(t)
  assert.deepEqual(check(root), [])
  assert.deepEqual(freezeReview(root), [])
  assert.deepEqual(json(root, MANIFEST).evaluation_tests.cases[0], { id: 'TEST-01', status: 'passed_on_candidate', evidence: ['r_candidat1'] })
})

test('le dossier du dépôt n\'est pas gelable tant qu\'aucun candidat n\'est inscrit, ou que des preuves manquent', () => {
  const { candidate } = json(repo, MANIFEST)
  if (candidate.freeze_date != null) return // dossier gelé : `--check` rejoue déjà la revue.
  const errors = freezeReview(repo)
  assert.ok(errors.length > 0)
  if (candidate.source_commit == null) assert.match(errors[0], /aucun candidat inscrit/)
})

test('revue de gel : une fonction revendiquée sans preuve la fait échouer', (t) => {
  for (const [what, change, pattern] of [
    ['test du refus absent du run', (root) => proof(root, (p) => { delete p.tests[NO] }), /FS-01 : fonction revendiquée sans preuve complète d'un cas refusé : .*aucun résultat sur le candidat/],
    ['test du cas accepté échoué', (root) => proof(root, (p) => { p.tests[YES].result = 'failed' }), /FS-01 .*cas accepté : .*échoué sur le candidat/],
    ['test instable', (root) => proof(root, (p) => { p.tests[YES].result = 'unstable' }), /FS-01 .*instable/],
    ['résultat repris du cache', (root) => proof(root, (p) => { p.steps[0].status = 'proven'; p.steps[0].origin = { job: 'j_0', run: 'r_ancien00', commit: OLD } }), /FS-01 .*repris du cache \(r_ancien00\).*--no-cache/],
    ['preuve d\'un autre commit', (root) => proof(root, (p) => { p.commit = OLD }), /FS-01 .*aucun résultat sur le candidat/],
    ['aucun cas refusé cité', (root) => edit(root, REGISTRY, (r) => { r.functions[0].refuse = [] }), /FS-01 : fonction revendiquée sans preuve complète d'un cas refusé/],
    ['recette retirée', (root) => rmSync(join(root, PROOFS, 'rec-test-02.json')), /TEST-02 \(FS-01\) : aucune recette Windows x86_64 sur le candidat/],
    ['recette jouée sous Linux', (root) => write(root, `${PROOFS}/rec-test-02.json`, recipe({ platform: 'linux_amd64' })), /TEST-02 .*aucune recette Windows x86_64/],
    ['recette échouée', (root) => write(root, `${PROOFS}/rec-test-02.json`, recipe({ verdict: 'failed' })), /TEST-02 .*échouée/],
    ['recette d\'un autre binaire', (root) => write(root, `${PROOFS}/rec-test-02.json`, recipe({ artifacts: [{ name: 'autre.exe', sha256: '2'.repeat(64) }] })), /TEST-02 .*artefact absent du candidat \(autre\.exe\)/],
    ['recette de l\'éditeur pour un essai de tiers', (root) => testCase(root, 'TEST-02', (c) => { c.performed_by = 'third_party' }), /TEST-02 .*par un tiers/],
    ['cas bloqué', (root) => testCase(root, 'TEST-01', (c) => { c.blocked_by = [68]; c.candidate = { result: 'blocked', evidence: [] } }), /TEST-01 \(FS-01\) : bloqué par #68/],
    ['test à compléter', (root) => testCase(root, 'TEST-01', (c) => { c.class = 'test_to_complete' }), /TEST-01 .*à compléter/],
    ['hors périmètre non confirmé', (root) => testCase(root, 'TEST-01', (c) => { c.out_of_scope = { decision: 'D-01', confirmed: false } }), /TEST-01 : hors périmètre sans décision confirmée \(D-01\)/],
    ['audit repris du cache', (root) => proof(root, (p) => { p.steps[1].status = 'proven'; p.steps[1].origin = { job: 'j_0', run: 'r_ancien00', commit: OLD } }), /TEST-01 .*« Audit » : repris du cache .*dépend du jour/],
    ['audit de la veille', (root) => proof(root, (p) => { p.finished_at = '2026-12-24T10:00:00.000Z' }), /TEST-01 .*« Audit » : joué le 2026-12-24, pas le jour du gel/],
    ['audit échoué', (root) => proof(root, (p) => { p.steps[1].status = 'failed' }), /TEST-01 .*« Audit » : échoué/],
    ['artefacts non inscrits', (root) => edit(root, MANIFEST, (m) => { m.candidate.artifacts = [] }), /aucun artefact du candidat inscrit/],
    ['candidat absent', (root) => edit(root, MANIFEST, (m) => { m.candidate.source_commit = null }), /aucun candidat inscrit/],
  ]) {
    const root = dossier(t)
    change(root)
    const errors = freezeReview(root)
    assert.ok(errors.some((e) => pattern.test(e)), `${what} : ${JSON.stringify(errors)}`)
    // Date de gel inscrite : le contrôle joué à chaque CI échoue aussi.
    assert.ok(check(root).some((e) => e.startsWith('revue de gel : ')), what)
  }
})

test('hors périmètre confirmé et audit rejoué le jour du gel : acceptés', (t) => {
  const root = dossier(t)
  testCase(root, 'TEST-02', (c) => { c.out_of_scope = { decision: 'D-01', confirmed: true } })
  rmSync(join(root, PROOFS, 'rec-test-02.json'))
  proof(root, (p) => { p.finished_at = '2026-12-24T10:00:00.000Z' })
  // 23 h 30 UTC la veille : déjà le 25 décembre à Paris.
  write(root, `${PROOFS}/r_candidat2.json`, run('r_candidat2', COMMIT, { finished_at: '2026-12-24T23:30:00.000Z' }))
  assert.deepEqual(freezeReview(root), [])
})

test('contrôle : chaque écart du registre et des fiches est refusé', (t) => {
  for (const [what, change, pattern] of [
    ['test renommé dans le code', (root) => write(root, 'crates/x/tests/acces.rs', '#[test]\nfn autre() {}\n'), /le_compte_admis_entre : fonction absente du fichier/],
    ['cas du plan absent', (root) => edit(root, REGISTRY, (r) => { r.cases.pop() }), /TEST-03 : dans le plan \(08\), absent du registre/],
    ['fonction de la cible absente', (root) => edit(root, REGISTRY, (r) => { r.functions.pop() }), /différentes de celles de la cible/],
    ['fonction exclue sans motif', (root) => edit(root, REGISTRY, (r) => { delete r.functions[1].reason }), /FS-02 : fonction non revendiquée sans motif/],
    ['un seul test pour le cas accepté et le cas refusé', (root) => edit(root, REGISTRY, (r) => { r.functions[0].refuse = [YES] }), /FS-01 : .* à la fois comme cas accepté et comme cas refusé/],
    ['classe inconnue', (root) => testCase(root, 'TEST-01', (c) => { c.class = 'reussi' }), /TEST-01 : classe "reussi" inconnue/],
    ['bloqué sans ticket', (root) => testCase(root, 'TEST-01', (c) => { c.candidate = { result: 'blocked', evidence: [] } }), /TEST-01 : « bloqué » va avec le ticket/],
    ['ticket sans « bloqué »', (root) => testCase(root, 'TEST-01', (c) => { c.blocked_by = [68] }), /TEST-01 : « bloqué » va avec le ticket/],
    ['réussi sans candidat', (root) => edit(root, MANIFEST, (m) => { m.candidate = { source_commit: null, freeze_date: null } }), /TEST-01 : « Réussi » sur le candidat, mais aucun candidat/],
    ['réussi sans fiche', (root) => testCase(root, 'TEST-01', (c) => { c.candidate.evidence = [] }), /TEST-01 : « Réussi » sur le candidat sans fiche/],
    ['réussi par une fiche absente', (root) => testCase(root, 'TEST-01', (c) => { c.candidate.evidence = ['r_inconnu00'] }), /fiche r_inconnu00 absente/],
    ['réussi alors que la fiche dit échoué', (root) => proof(root, (p) => { p.tests[NO].result = 'failed' }), /TEST-01 : « Réussi » sur le candidat, mais .*échoué/],
    ['jugement indépendant sans fiche du CESTI', (root) => testCase(root, 'TEST-02', (c) => { c.independent = { result: 'passed', evidence: ['rec-test-02'] } }), /TEST-02 : résultat indépendant sans fiche concordante du CESTI/],
    ['tableaux modifiés à la main', (root) => write(root, COVERAGE, readFileSync(join(root, COVERAGE), 'utf8').replace('Réussi (2 sur 2)', 'Réussi (9 sur 9)')), /tableaux différents/],
    ['statut du manifeste modifié à la main', (root) => edit(root, MANIFEST, (m) => { m.evaluation_tests.cases[2].status = 'passed_on_candidate' }), /TEST-03, statut différent du registre/],
    ['journal complet déposé', (root) => write(root, `${PROOFS}/run.log`, 'journal'), /run\.log : seules des fiches JSON/],
    ['fiche trop grosse', (root) => proof(root, (p) => { p.note = 'x'.repeat(65 * 1024) }), /plus de 64 Ko/],
    ['mot de passe dans une fiche', (root) => write(root, `${PROOFS}/rec-test-02.json`, recipe({ method: 'psql postgres://admin:motdepasse@db/x' })), /identifiants dans une URL/],
    ['courriel dans une fiche', (root) => write(root, `${PROOFS}/rec-test-02.json`, recipe({ executed_by: 'jean@societe.fr' })), /adresse de courriel/],
    ['recette sans système exact', (root) => write(root, `${PROOFS}/rec-test-02.json`, recipe({ os: '' })), /champ « os » vide/],
    ['recette sans empreinte', (root) => write(root, `${PROOFS}/rec-test-02.json`, recipe({ originals: [{ name: 'releve.txt' }] })), /« originals » : nom et SHA-256 attendus/],
    ['reprise du cache sans origine', (root) => proof(root, (p) => { p.steps[0].status = 'proven' }), /reprise du cache sans son origine/],
    ['correctif sans échec avant', (root) => edit(root, REGISTRY, (r) => { r.regressions = [{ subject: 'Correctif', tests: [NO], before: 'r_candidat1', after: 'r_candidat1' }] }), /Correctif : .* n'est pas « Échoué » dans r_candidat1/],
  ]) {
    const root = dossier(t)
    change(root)
    const errors = check(root)
    assert.ok(errors.some((e) => pattern.test(e)), `${what} : ${JSON.stringify(errors)}`)
  }
})

test('tableaux : une reprise du cache se lit comme telle, et le candidat inscrit n\'y change rien', (t) => {
  const root = dossier(t)
  proof(root, (p) => { p.steps[0].status = 'proven'; p.steps[0].origin = { job: 'j_0', run: 'r_ancien00', commit: OLD } })
  refresh(root)
  const tables = readFileSync(join(root, COVERAGE), 'utf8')
  assert.match(tables, /2 tests cités, dont 2 repris du cache/)
  edit(root, MANIFEST, (m) => { m.candidate.source_commit = OLD })
  refresh(root)
  assert.equal(readFileSync(join(root, COVERAGE), 'utf8'), tables)
})

test('--write : un seul passage suffit, même sans repères ; un repère en double est refusé sans rien écrire', (t) => {
  const root = dossier(t)
  const doc = () => readFileSync(join(root, COVERAGE), 'utf8')
  const first = doc()
  assert.match(first, /TEST-01/)
  refresh(root)
  assert.equal(doc(), first)
  write(root, COVERAGE, `${first}${first}`)
  assert.throws(() => refresh(root), /repère des tableaux manque ou se répète/)
  assert.equal(doc(), `${first}${first}`)
  assert.ok(check(root).some((e) => e.includes('tableaux différents')))
})

test('missingTest : présence exacte, par langage', (t) => {
  const root = dossier(t)
  write(root, 'a.spec.ts', "it('dit l\\'essentiel', () => {})\nit.skip('sauté', () => {})\nit.each([1])('cas %s', () => {})\n")
  write(root, 'ci.sh', 'ok "archive altérée : refusée"\n')
  for (const ref of [YES, NO, "a.spec.ts::dit l'essentiel", 'a.spec.ts::cas %s', 'ci.sh::archive altérée : refusée']) assert.equal(missingTest(root, ref), null, ref)
  for (const [ref, pattern] of [
    ['crates/x/tests/acces.rs::aide', /n'est pas un test/], ['crates/x/tests/acces.rs::absent', /fonction absente/], ['crates/y.rs::x', /fichier absent/],
    ['a.spec.ts::sauté', /test sauté/], ['a.spec.ts::dit', /test absent/], ['ci.sh::archive', /libellé absent/], ['a.spec.ts', /forme attendue/],
  ]) assert.match(missingTest(root, ref) ?? '', pattern, ref)
})

test('registre du dépôt : 46 cas, chacun classé', () => {
  const { cases } = loadRegistry(repo)
  assert.equal(cases.length, 46)
  assert.ok(cases.every((c) => c.class && c.functions.length > 0))
})
