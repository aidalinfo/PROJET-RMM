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

test('gitleaks : chaque [[allowlists]] porte une date de réexamen', () => {
  const ok = '[[allowlists]]\ndescription = "x ; réexamen avant le 2027-06-01"\npaths = [\'\'\'a\'\'\']\n'
  assert.deepEqual(check(gitleaksExceptions(ok, 'g'), TODAY), [])
  const ko = '[extend]\nuseDefault = true\n[[allowlists]]\ndescription = "sans date"\n[[allowlists]]\nregexes = []\n'
  const errors = check(gitleaksExceptions(ko, 'g'), TODAY)
  assert.equal(errors.length, 2)
})

test('gitleaks : la table [allowlist] unique (sans date possible) est refusée', () => {
  assert.match(check(gitleaksExceptions('[allowlist]\npaths = []\n', 'g'), TODAY)[0], /interdite/)
})

test('fichiers du dépôt : exceptions lisibles, crates des avis Rust nommés', () => {
  const audit = auditExceptions(readFileSync('.cargo/audit.toml', 'utf8'), '.cargo/audit.toml')
  assert.deepEqual(audit.map((e) => e.crate).sort(), ['libsqlite3-sys', 'rsa'])
  assert.ok(audit.every((e) => e.due))
  const leaks = gitleaksExceptions(readFileSync('.gitleaks.toml', 'utf8'), '.gitleaks.toml')
  assert.ok(leaks.length >= 1 && leaks.every((e) => e.due))
})
