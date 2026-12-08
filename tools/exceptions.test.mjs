// Tests de tools/exceptions.mjs (issues #38 et #41) : job `audit` de .seve/workflows/checks.yml.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { auditExceptions, gitleaksExceptions, check } from './exceptions.mjs'

const TODAY = '2026-12-07'

test('audit : une exception datée et attribuée à un crate est en règle', () => {
  const text = 'ignore = [\n  # RUSTSEC-2026-0459 : motif en commentaire, ignoré\n  "RUSTSEC-2026-0459", # crate libsqlite3-sys ; réexamen avant le 2027-03-07\n]\n'
  const ex = auditExceptions(text, 'a.toml')
  assert.deepEqual(ex.map((e) => [e.id, e.crate, e.due]), [['RUSTSEC-2026-0459', 'libsqlite3-sys', '2027-03-07']])
  assert.deepEqual(check(ex, TODAY, { requireCrate: true }), [])
})

test('audit : sans date, date dépassée ou trop lointaine, refusée', () => {
  const missing = auditExceptions('"RUSTSEC-2026-0459", # crate x\n', 'a')
  assert.match(check(missing, TODAY)[0], /absent/)
  const expired = auditExceptions('"RUSTSEC-2026-0459", # crate x ; réexamen avant le 2026-12-06\n', 'a')
  assert.match(check(expired, TODAY)[0], /échéance dépassée/)
  const far = auditExceptions('"RUSTSEC-2026-0459", # crate x ; réexamen avant le 2028-01-01\n', 'a')
  assert.match(check(far, TODAY)[0], /au-delà de 366 jours/)
  const invalid = auditExceptions('"RUSTSEC-2026-0459", # crate x ; réexamen avant le 2027-02-30\n', 'a')
  assert.match(check(invalid, TODAY)[0], /invalide/)
})

test("audit : l'échéance du jour même est encore valable, celle de la veille non", () => {
  const ex = auditExceptions('"RUSTSEC-2026-0459", # crate x ; réexamen avant le 2026-12-07\n', 'a')
  assert.deepEqual(check(ex, '2026-12-07'), [])
  assert.equal(check(ex, '2026-12-08').length, 1)
})

test('audit : un avis RustSec sans crate est refusé, un GHSA npm non', () => {
  const rust = auditExceptions('"RUSTSEC-2023-0071", # réexamen avant le 2027-03-07\n', 'a')
  assert.match(check(rust, TODAY, { requireCrate: true })[0], /crate <nom>/)
  const npm = auditExceptions('    - GHSA-g3hv-75wg-m249 # réexamen avant le 2027-03-07\n', 'p')
  assert.deepEqual(check(npm, TODAY, { requireCrate: true }), [])
})

const HEAD = '[extend]\nuseDefault = true\n'
const ALLOW = (description = 'x ; réexamen avant le 2027-06-01') =>
  `[[allowlists]]\ndescription = "${description}"\ncondition = "AND"\npaths = ['''^a\\.ts$''']\nregexes = ['''^jeton-temoin$''']\n`
const gitleaks = (text) => check(gitleaksExceptions(text, 'g'), TODAY)

test('gitleaks : chaque [[allowlists]] porte une date de réexamen', () => {
  assert.deepEqual(gitleaks(HEAD + ALLOW()), [])
  const errors = gitleaks(HEAD + ALLOW('sans date') + ALLOW('x ; réexamen avant le 2026-01-01'))
  assert.equal(errors.length, 2)
})

test('gitleaks : la table [allowlist] unique (sans date possible) est refusée', () => {
  assert.match(gitleaks(HEAD + '[allowlist]\npaths = []\n')[0], /interdite/)
})

test('gitleaks : `disabledRules` est refusé (issue #38)', () => {
  const errors = gitleaks('[extend]\nuseDefault = true\ndisabledRules = ["generic-api-key"]\n' + ALLOW())
  assert.equal(errors.length, 1)
  assert.match(errors[0], /disabledRules/)
  // Clé entre guillemets, ou table [extend] en ligne : refusées aussi.
  assert.ok(gitleaks(HEAD + '"disabledRules" = ["private-key"]\n').length > 0)
  assert.ok(gitleaks('extend = { useDefault = true, disabledRules = ["private-key"] }\n').length > 0)
})

test('gitleaks : [extend] sans useDefault, ou lu ailleurs (`path`, `url`), est refusé', () => {
  assert.match(gitleaks(ALLOW())[0], /useDefault = true` absent/)
  assert.match(gitleaks('[extend]\nuseDefault = false\n')[0], /doit valoir true/)
  assert.match(gitleaks(HEAD + 'path = "autre.toml"\n')[0], /clé `path` interdite/)
})

test('gitleaks : toute table de règle est refusée', () => {
  for (const table of ['[[rules]]', '[[rules.allowlists]]', '[rules.allowlist]', '[[allowlist]]', '[[ rules ]]']) {
    const errors = gitleaks(`${HEAD}${table}\nid = "generic-api-key"\nregex = '''x'''\n`)
    assert.equal(errors.length, 1, table)
    assert.match(errors[0], /interdite/, table)
  }
})

test('gitleaks : une exception sans fichier ET valeur (condition AND) est refusée', () => {
  const sansAnd = HEAD + ALLOW().replace('condition = "AND"\n', '')
  assert.match(gitleaks(sansAnd)[0], /condition = "AND"/)
  const or = HEAD + ALLOW().replace('"AND"', '"OR"')
  assert.match(gitleaks(or)[0], /condition = "AND"/)
  const sansPaths = HEAD + ALLOW().replace(/paths = .*\n/, '')
  assert.match(gitleaks(sansPaths)[0], /sans `paths`/)
  const sansRegexes = HEAD + ALLOW().replace(/regexes = .*\n/, '')
  assert.match(gitleaks(sansRegexes)[0], /sans `regexes`/)
  const vide = HEAD + ALLOW().replace(/regexes = .*\n/, 'regexes = [ ]\n')
  assert.match(gitleaks(vide)[0], /`regexes` vide/)
  const videMultiligne = HEAD + ALLOW().replace(/regexes = .*\n/, 'regexes = [\n]\n')
  assert.match(gitleaks(videMultiligne)[0], /`regexes` vide/)
  const multiligne = HEAD + ALLOW().replace(/regexes = .*\n/, "regexes = [\n  '''^a$''',\n]\n")
  assert.deepEqual(gitleaks(multiligne), [])
})

test('gitleaks : clés d’exception larges (stopwords, commits, regexTarget) et lignes inconnues refusées', () => {
  for (const extra of ['stopwords = ["x"]\n', 'commits = ["abc"]\n', 'regexTarget = "line"\n']) {
    assert.match(gitleaks(HEAD + ALLOW() + extra)[0], /interdite/, extra)
  }
  assert.match(gitleaks(HEAD + 'n importe quoi\n')[0], /non reconnue/)
})

test('fichiers du dépôt : exceptions lisibles, crates des avis Rust nommés', () => {
  const audit = auditExceptions(readFileSync('.cargo/audit.toml', 'utf8'), '.cargo/audit.toml')
  assert.deepEqual(audit.map((e) => e.crate).sort(), ['libsqlite3-sys', 'rsa'])
  assert.ok(audit.every((e) => e.due))
  const leaks = gitleaksExceptions(readFileSync('.gitleaks.toml', 'utf8'), '.gitleaks.toml')
  assert.ok(leaks.length >= 1 && leaks.every((e) => e.due))
  assert.deepEqual(check(leaks, TODAY), [])
})
