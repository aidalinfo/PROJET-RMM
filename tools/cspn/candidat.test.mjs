// Tests de `node tools/cspn/dossier.mjs --candidat` (job `dossier-cspn` de .seve/workflows/checks.yml, issue #75).
// La vraie ligne de commande, dans un dépôt git d'essai : jamais sur le dossier du dépôt, dont le candidat ne
// s'inscrit que par une décision humaine. Un refus, une simulation et une reprise laissent le fichier 13 intact,
// à l'octet près, sans fichier de plus.
//
//   node --test tools/cspn/candidat.test.mjs
import { after, before, test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { COVERAGE, REGISTRY } from './couverture.mjs'
import { DOSSIER, MANIFEST, refreshManifest } from './dossier.mjs'

const source = fileURLToPath(new URL('../..', import.meta.url))
const V = '1.2.3'
const NOTHING = { version: null, tag: null, source_commit: null }
let base
let model
let commit // porte 1.2.3
let next // porte 1.2.4, descend de `commit`
let aside // porte 1.2.3, sur une branche jamais intégrée

const write = (root, path, content) => {
  mkdirSync(dirname(join(root, path)), { recursive: true })
  writeFileSync(join(root, path), typeof content === 'string' ? content : `${JSON.stringify(content, null, 2)}\n`)
}
const text = (root) => readFileSync(join(root, MANIFEST), 'utf8')
const edit = (root, change) => { const m = JSON.parse(text(root)); change(m); write(root, MANIFEST, m) }
const git = (root, ...args) => execFileSync('git', ['-C', root, '-c', 'user.name=essai', '-c', 'user.email=essai@example.invalid', '-c', 'commit.gpgsign=false', '-c', 'tag.gpgsign=false', ...args], { encoding: 'utf8' }).trim()
const run = (root, ...args) => {
  const r = spawnSync(process.execPath, [join(root, 'tools/cspn/dossier.mjs'), ...args], { encoding: 'utf8' })
  return { code: r.status, out: r.stdout, err: r.stderr }
}
const inscribe = (root, version, sha, ...more) => run(root, '--candidat', '--version', version, '--commit', sha, ...more)

before(() => {
  // Chemin réel : la commande ne démarre que si son chemin est celui du module, liens résolus.
  base = realpathSync(mkdtempSync(join(tmpdir(), 'rmm-candidat-')))
  model = join(base, 'modele')
  for (const path of ['tools/cspn/dossier.mjs', 'tools/cspn/couverture.mjs', 'tools/release/errors.mjs', 'tools/release/verifier-dist.mjs', 'tools/release/versions-retirees.mjs']) cpSync(join(source, path), join(model, path), { recursive: true })
  write(model, 'tools/release/versions-retirees.json', { versions: [] })
  write(model, `${DOSSIER}/README.md`, '# Dossier\n')
  write(model, `${DOSSIER}/08-plan-evaluation-et-recette.md`, '| TEST-01 | essai |\n')
  write(model, `${DOSSIER}/14-registre-issues.md`, '#62\n')
  write(model, `${DOSSIER}/02-cible-de-securite.md`, '### FS-01 — essai\n')
  // Couverture minimale : une fonction non revendiquée, un essai du laboratoire, aucune fiche.
  const open = { result: 'not_executed', evidence: [] }
  write(model, REGISTRY, { functions: [{ id: 'FS-01', claimed: false, reason: 'Essai.', accept: [], refuse: [] }], cases: [{ id: 'TEST-01', class: 'cesti', functions: ['FS-01'], tests: [], missing: 'Essai.', blocked_by: [], candidate: open, independent: open }] })
  write(model, COVERAGE, '# Couverture\n')
  // Vrai manifeste, sauf ce que le dossier d'essai ne contient pas. Candidat remis à vide : ces essais restent
  // valables le jour où un candidat est inscrit pour de bon.
  const real = JSON.parse(text(source))
  write(model, MANIFEST, { ...real, candidate: { ...real.candidate, ...NOTHING, replaced_candidates: undefined }, evaluation_tests: { cases: [{ id: 'TEST-01' }] }, issues: { new_children: [{ key: 'DOS-01', number: 62 }] } })
  refreshManifest(model)
  write(model, 'apps/console/package.json', { version: V })
  git(model, 'init', '-q')
  git(model, 'add', '.')
  git(model, 'commit', '-qm', 'version 1.2.3')
  commit = git(model, 'rev-parse', 'HEAD')
  git(model, 'tag', '-a', `v${V}`, '-m', 'essai')
  git(model, 'checkout', '-qb', 'a-part')
  git(model, 'commit', '-q', '--allow-empty', '-m', 'jamais intégré')
  aside = git(model, 'rev-parse', 'HEAD')
  git(model, 'checkout', '-q', '-')
  write(model, 'apps/console/package.json', { version: '1.2.4' })
  git(model, 'commit', '-qam', 'version 1.2.4')
  next = git(model, 'rev-parse', 'HEAD')
  git(model, 'tag', 'v1.2.4')
})
after(() => rmSync(base, { recursive: true, force: true }))

function copy (t) {
  const root = mkdtempSync(join(base, 'copie-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  cpSync(model, root, { recursive: true })
  return root
}

/** Joue `action` et vérifie que rien n'a bougé dans le dépôt d'essai, fichiers nouveaux compris. */
function untouched (root, action) {
  const state = () => ({ manifest: text(root), inode: statSync(join(root, MANIFEST)).ino, status: git(root, 'status', '--porcelain') })
  const previous = state()
  const result = action()
  assert.deepEqual(state(), previous)
  return result
}

/** Vérifie un refus (code 1, motif, rien de modifié), en vrai puis en simulation, sur une copie préparée. */
const refusals = (t) => (pattern, version, sha, prepare = () => {}, options = []) => {
  const root = copy(t)
  prepare(root)
  for (const more of [[], ['--simulation']]) {
    const { code, out, err } = untouched(root, () => inscribe(root, version, sha, ...options, ...more))
    assert.equal(code, 1, `${pattern} : ${out}${err}`)
    assert.match(err, pattern)
    assert.doesNotMatch(err, /^\s+at /m, 'pas de trace de pile')
  }
}

test('simulation : tout est vérifié et annoncé, rien n\'est écrit', (t) => {
  const root = copy(t)
  const { code, out, err } = untouched(root, () => inscribe(root, V, commit, '--simulation'))
  assert.equal(code, 0, err)
  assert.match(out, /simulation, rien n'est écrit/)
  assert.match(out, /version : null → "1\.2\.3"/)
  assert.match(out, /tag : null → "v1\.2\.3"/)
  assert.ok(out.includes(`source_commit : null → "${commit}"`), out)
})

test('inscription : trois champs changent, eux seuls, et le dossier reste cohérent', (t) => {
  const root = copy(t)
  const previous = JSON.parse(text(root))
  const { code, out, err } = inscribe(root, V, commit)
  assert.equal(code, 0, err)
  assert.match(out, /candidat inscrit/)
  // L'inscription désigne une version ; elle n'atteste ni gel, ni artefact reçu, ni périmètre arrêté.
  assert.match(out, /ne vaut ni gel, ni attestation/)
  assert.deepEqual(JSON.parse(text(root)), { ...previous, candidate: { ...previous.candidate, version: V, tag: `v${V}`, source_commit: commit } })
  assert.equal(git(root, 'status', '--porcelain'), `M ${MANIFEST}`)
  assert.equal(run(root, '--check').code, 0)
  // Un recalcul des empreintes ne perd pas le candidat.
  assert.equal(run(root, '--write').code, 0)
  assert.equal(JSON.parse(text(root)).candidate.source_commit, commit)
})

test('reprise : même candidat déjà inscrit, réussite sans réécriture ni doublon', (t) => {
  const root = copy(t)
  assert.equal(inscribe(root, V, commit).code, 0)
  for (const more of [[], ['--simulation']]) {
    const { code, out, err } = untouched(root, () => inscribe(root, V, commit, ...more))
    assert.equal(code, 0, err)
    assert.match(out, /déjà inscrit/)
  }
  assert.equal(text(root).split(commit).length, 2, 'commit écrit une seule fois')
})

test('refus : code 1, motif, rien n\'est modifié, en simulation comme en vrai', (t) => {
  const refused = refusals(t)
  // Version et commit
  for (const bad of ['v1.2.3', '1.2', 'latest', '1.2.3\n']) refused(/version .*invalide/s, bad, commit)
  for (const bad of [commit.slice(0, 12), commit.toUpperCase(), 'HEAD']) refused(/commit complet de 40 caractères/, V, bad)
  refused(/absent de ce dépôt/, V, 'a'.repeat(40))
  refused(/porte la version 1\.2\.4, pas 1\.2\.3/, V, next)
  refused(/porte la version 1\.2\.3, pas 1\.2\.4/, '1.2.4', commit)
  refused(/absent de l'historique/, V, aside)
  refused(/version 1\.2\.3 retirée le 2026-12-01/, V, commit, (root) => retire(root, V))
  refused(/étiquette v1\.2\.3 .*autre commit/, V, commit, (root) => git(root, 'tag', '-f', `v${V}`, next))
  refused(/étiquette v1\.2\.3 absente de ce clone/, V, commit, (root) => git(root, 'tag', '-d', `v${V}`))
  // État du dossier
  refused(/autre candidat .*1\.2\.4/, V, commit, (root) => edit(root, (m) => Object.assign(m.candidate, { version: '1.2.4', tag: 'v1.2.4', source_commit: next })))
  refused(/inscription incomplète/, V, commit, (root) => edit(root, (m) => { m.candidate.version = V }))
  refused(/empreinte ou taille différente/, V, commit, (root) => write(root, `${DOSSIER}/README.md`, '# Modifié\n'))
  refused(/JSON illisible/, V, commit, (root) => write(root, MANIFEST, '{ pas du JSON'))
  refused(/objet « candidate » absent/, V, commit, (root) => edit(root, (m) => { delete m.candidate }))
})

const inscribed = (t) => { const root = copy(t); assert.equal(inscribe(root, V, commit).code, 0); return root }
const retire = (root, version) => write(root, 'tools/release/versions-retirees.json', { versions: [{ version, date: '2026-12-01', motif: 'régression', remplacee_par: null }] })

test('remplacement : simulation, puis écriture du nouveau candidat et de la trace de l\'ancien', (t) => {
  const root = inscribed(t)
  const previous = JSON.parse(text(root))
  const first = { version: V, tag: `v${V}`, source_commit: commit }
  const simulated = untouched(root, () => inscribe(root, '1.2.4', next, '--remplace', V, '--simulation'))
  assert.equal(simulated.code, 0, simulated.err)
  assert.match(simulated.out, /simulation, rien n'est écrit/)
  const { code, out, err } = inscribe(root, '1.2.4', next, '--remplace', V)
  assert.equal(code, 0, err)
  for (const o of [out, simulated.out]) {
    assert.match(o, /version : "1\.2\.3" → "1\.2\.4"/)
    assert.ok(o.includes(`trace de l'ancien candidat : 1.2.3, commit ${commit}`), o)
    assert.ok(o.includes(`--candidat --version ${V} --commit ${commit} --remplace 1.2.4`), o)
  }
  assert.deepEqual(JSON.parse(text(root)), { ...previous, candidate: { ...previous.candidate, version: '1.2.4', tag: 'v1.2.4', source_commit: next, replaced_candidates: [first] } })
  assert.equal(run(root, '--check').code, 0)
  assert.equal(run(root, '--write').code, 0)
  assert.deepEqual(JSON.parse(text(root)).candidate.replaced_candidates, [first], 'un recalcul garde la trace')
})

test('remplacement repris à l\'identique : réussite, ni réécriture ni seconde trace', (t) => {
  const root = inscribed(t)
  const again = ['1.2.4', next, '--remplace', V]
  assert.equal(inscribe(root, ...again).code, 0)
  for (const args of [again, [...again, '--simulation'], ['1.2.4', next]]) {
    const { code, out, err } = untouched(root, () => inscribe(root, ...args))
    assert.equal(code, 0, err)
    assert.match(out, /déjà inscrit/)
  }
  assert.equal(JSON.parse(text(root)).candidate.replaced_candidates.length, 1)
})

test('retour arrière : la commande annoncée remet l\'ancien candidat, sans perdre la trace', (t) => {
  const root = inscribed(t)
  const { out } = inscribe(root, '1.2.4', next, '--remplace', V)
  const back = out.match(/dossier\.mjs (--candidat .*)$/m)[1].split(' ')
  assert.equal(run(root, ...back).code, 0)
  const { candidate } = JSON.parse(text(root))
  assert.deepEqual([candidate.version, candidate.tag, candidate.source_commit], [V, `v${V}`, commit])
  assert.deepEqual(candidate.replaced_candidates.map((c) => c.version), [V, '1.2.4'])
  assert.equal(run(root, '--check').code, 0)
})

test('remplacement : un candidat dont la version vient d\'être retirée se remplace', (t) => {
  const root = inscribed(t)
  retire(root, V)
  const { code, err } = inscribe(root, '1.2.4', next, '--remplace', V)
  assert.equal(code, 0, err)
})

test('remplacement refusé : tout écart, sans rien modifier', (t) => {
  const refused = refusals(t)
  const first = (root) => assert.equal(inscribe(root, V, commit).code, 0)
  const second = (root) => { first(root); assert.equal(inscribe(root, '1.2.4', next, '--remplace', V).code, 0) }
  // Version précédente
  refused(/aucun candidat inscrit/, '1.2.4', next, () => {}, ['--remplace', V])
  for (const wrong of ['1.2.2', 'v1.2.3', commit]) refused(/le candidat inscrit est 1\.2\.3, pas /, '1.2.4', next, first, ['--remplace', wrong])
  refused(/--remplace 1\.2\.3/, '1.2.4', next, first) // sans l'option : refus, qui dit comment faire
  refused(/version identique/, V, commit, first, ['--remplace', V])
  refused(/ne dit pas qu'il a remplacé 1\.2\.2/, '1.2.4', next, second, ['--remplace', '1.2.2'])
  refused(/ne dit pas qu'il a remplacé 1\.2\.4/, V, commit, first, ['--remplace', '1.2.4'])
  // Contrôles du nouveau candidat conservés
  refused(/porte la version 1\.2\.3, pas 1\.2\.4/, '1.2.4', commit, first, ['--remplace', V])
  refused(/étiquette v1\.2\.4 absente/, '1.2.4', next, (root) => { first(root); git(root, 'tag', '-d', 'v1.2.4') }, ['--remplace', V])
  refused(/étiquette v1\.2\.4 .*autre commit/, '1.2.4', next, (root) => { first(root); git(root, 'tag', '-f', 'v1.2.4', commit) }, ['--remplace', V])
  refused(/version 1\.2\.4 retirée/, '1.2.4', next, (root) => { first(root); retire(root, '1.2.4') }, ['--remplace', V])
  // Trace abîmée à la main
  refused(/trace/, V, commit, (root) => { second(root); edit(root, (m) => { m.candidate.replaced_candidates[0].tag = null }) }, ['--remplace', '1.2.4'])
})

test('écriture impossible : refus, fichier 13 intact', (t) => {
  const root = copy(t)
  // Le nom du fichier provisoire est déjà pris : l'écriture échoue avant de toucher au manifeste.
  mkdirSync(join(root, `${MANIFEST}.tmp`))
  const { code, err } = untouched(root, () => inscribe(root, V, commit))
  assert.equal(code, 1)
  assert.match(err, /écriture impossible/)
})

test('option absente, inconnue, répétée ou d\'un autre mode : code 2, rien n\'est écrit', (t) => {
  const root = copy(t)
  const complete = ['--candidat', '--version', V, '--commit', commit]
  for (const args of [
    ['--candidat'], ['--candidat', '--version', V], ['--candidat', '--commit', commit], ['--candidat', '--version'],
    ['--candidat', '--version', V, '--commit', '--simulation'],
    [...complete, '--remplace'], [...complete, '--remplace', '1.2.2', '--remplace', '1.2.1'], ['--candidat', '--remplace', V],
    [...complete, '--simulaton'], [...complete, '--write'], [...complete, '--version', '1.2.4'], [...complete, 'x'],
    ['--write', '--simulation'], ['--check', '--candidat'], ['--version', V, '--commit', commit],
  ]) {
    const { code, err } = untouched(root, () => run(root, ...args))
    assert.equal(code, 2, args.join(' '))
    assert.match(err, /usage/)
  }
})

test('--gel : refusé sans candidat, puis tant que ses artefacts ne sont pas inscrits, sans rien écrire', (t) => {
  const root = copy(t)
  for (const [prepare, pattern] of [[() => {}, /aucun candidat inscrit/], [() => assert.equal(inscribe(root, V, commit).code, 0), /aucun artefact du candidat inscrit/]]) {
    prepare()
    const { code, err } = untouched(root, () => run(root, '--gel'))
    assert.equal(code, 1, err)
    assert.match(err, pattern)
    assert.match(err, /revue de gel : refusée/)
  }
})

test('--check refuse un candidat écrit à la main, incomplet ou contradictoire', (t) => {
  const root = copy(t)
  const full = { version: V, tag: `v${V}`, source_commit: commit }
  for (const [fields, pattern] of [
    [{ ...full, tag: null }, /inscription incomplète/],
    [{ ...full, tag: 'v1.2.4' }, /étiquette/],
    [{ ...full, version: 'v1.2.3', tag: 'vv1.2.3' }, /version/],
    [{ ...full, source_commit: commit.slice(0, 12) }, /commit/],
  ]) {
    edit(root, (m) => Object.assign(m.candidate, fields))
    const { code, err } = run(root, '--check')
    assert.equal(code, 1, JSON.stringify(fields))
    assert.match(err, pattern)
  }
  edit(root, (m) => Object.assign(m.candidate, full))
  assert.equal(run(root, '--check').code, 0)
  // Trace des candidats remplacés
  const trace = (fields) => { edit(root, (m) => Object.assign(m.candidate, fields)); return run(root, '--check') }
  for (const fields of [{ replaced_candidates: {} }, { replaced_candidates: [null] }, { replaced_candidates: [{ ...full, source_commit: 'abc' }] }, { replaced_candidates: [{ version: V }] }]) {
    const { code, err } = trace(fields)
    assert.equal(code, 1, JSON.stringify(fields))
    assert.match(err, /trace/)
  }
  assert.equal(trace({ replaced_candidates: [{ version: '1.2.2', tag: 'v1.2.2', source_commit: next }] }).code, 0)
  assert.match(trace(NOTHING).err, /trace .*sans candidat/, 'candidat effacé à la main')
})
