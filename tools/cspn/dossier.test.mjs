// Tests de tools/cspn/dossier.mjs (job `dossier-cspn` de .seve/workflows/checks.yml) : vert sur l'arbre
// du dépôt, puis, sur une copie temporaire du dossier, rouge pour chaque écart qu'il doit voir, et
// `--write` qui remet les empreintes d'aplomb.
//
//   node --test tools/cspn/dossier.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { appendFileSync, cpSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { checkDossier, DOSSIER, MANIFEST, refreshManifest, relativeLinks } from './dossier.mjs'

const repo = fileURLToPath(new URL('../..', import.meta.url))
const script = fileURLToPath(new URL('./dossier.mjs', import.meta.url))

/** Copie le dossier dans un dépôt temporaire, avec les fichiers que ses liens visent. */
function copy (t) {
  const root = mkdtempSync(join(tmpdir(), 'rmm-cspn-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  mkdirSync(join(root, 'docs/certification'), { recursive: true })
  cpSync(join(repo, DOSSIER), join(root, DOSSIER), { recursive: true })
  // Cibles des liens : créées vides, seule leur existence compte.
  for (const name of ['README.md', 'SECURITY.md']) writeFileSync(join(root, name), '')
  return root
}

const edit = (root, rel, fn) => writeFileSync(join(root, rel), fn(readFileSync(join(root, rel), 'utf8')))
const manifest = (root) => JSON.parse(readFileSync(join(root, MANIFEST), 'utf8'))

test('le dossier du dépôt est cohérent', () => {
  assert.deepEqual(checkDossier(repo), [])
  const res = spawnSync(process.execPath, [script, '--check'], { encoding: 'utf8' })
  assert.equal(res.status, 0, res.stderr)
  assert.match(res.stdout, /dossier CSPN : cohérent/)
})

test('relativeLinks ignore URL, ancres seules et courriels, et retire l\'ancre', () => {
  const md = '[a](https://x.fr) [b](#ici) [c](mailto:a@b.fr) [d](02-cible.md#s) [e](../../CDC.md "titre")'
  assert.deepEqual(relativeLinks(md), ['02-cible.md', '../../CDC.md'])
})

test('un document modifié sans recalcul est refusé, puis --write le remet d\'aplomb', (t) => {
  const root = copy(t)
  // Liens et tests cités : le code est hors de la copie, on ne garde que les écarts d'empreinte.
  const hashErrors = () => checkDossier(root).filter((e) => !e.includes(' : lien ') && !e.includes(' : fichier absent') && !/ : recette \S+ absente$/.test(e))
  assert.deepEqual(hashErrors(), [])
  appendFileSync(join(root, DOSSIER, '00-synthese-audit.md'), '\nAjout.\n')
  assert.deepEqual(hashErrors(), [`${DOSSIER}/00-synthese-audit.md : empreinte ou taille différente du manifeste (node tools/cspn/dossier.mjs --write)`])
  const before = manifest(root).documents.find((d) => d.path.endsWith('00-synthese-audit.md')).status
  refreshManifest(root)
  assert.deepEqual(hashErrors(), [])
  assert.equal(manifest(root).documents.find((d) => d.path.endsWith('00-synthese-audit.md')).status, before)
})

test('un document absent du manifeste est refusé, puis ajouté par --write', (t) => {
  const root = copy(t)
  writeFileSync(join(root, DOSSIER, '16-nouveau.md'), '# Nouveau\n')
  assert.ok(checkDossier(root).includes(`${DOSSIER}/16-nouveau.md : document du dossier absent du manifeste (node tools/cspn/dossier.mjs --write)`))
  refreshManifest(root)
  const added = manifest(root).documents.find((d) => d.path === `${DOSSIER}/16-nouveau.md`)
  assert.equal(added.status, 'draft_not_approved')
  assert.equal(added.bytes, 10)
  assert.ok(!manifest(root).documents.some((d) => d.path === MANIFEST), 'le manifeste ne se liste pas')
})

test('un document listé mais supprimé est refusé', (t) => {
  const root = copy(t)
  rmSync(join(root, DOSSIER, '05-menaces-et-risques.md'))
  assert.ok(checkDossier(root).includes(`${MANIFEST} : ${DOSSIER}/05-menaces-et-risques.md listé mais absent du dépôt`))
})

test('un lien relatif cassé est refusé, un lien vers un document du dossier est accepté', (t) => {
  const root = copy(t)
  edit(root, `${DOSSIER}/README.md`, (s) => `${s}\n[ok](02-cible-de-securite.md#biens) [ko](99-inexistant.md)\n`)
  refreshManifest(root)
  const errors = checkDossier(root)
  assert.ok(errors.includes(`${DOSSIER}/README.md : lien 99-inexistant.md vers un chemin absent (${DOSSIER}/99-inexistant.md)`))
  assert.ok(!errors.some((e) => e.includes(' : lien 02-cible-de-securite.md')))
})

test('un fichier hors du dossier listé dans « documents » est refusé', (t) => {
  const root = copy(t)
  const m = manifest(root)
  m.documents.push({ path: 'README.md', sha256: '0'.repeat(64), bytes: 0, status: 'draft_not_approved' })
  writeFileSync(join(root, MANIFEST), JSON.stringify(m, null, 2))
  assert.ok(checkDossier(root).includes(`${MANIFEST} : README.md listé dans « documents » mais hors de ${DOSSIER}`))
})

test('un lien qui sort du dépôt est refusé', (t) => {
  const root = copy(t)
  edit(root, `${DOSSIER}/README.md`, (s) => `${s}\n[dehors](../../../../etc/passwd)\n`)
  assert.ok(checkDossier(root).includes(`${DOSSIER}/README.md : lien ../../../../etc/passwd hors du dépôt`))
})

test('un cas d\'essai du plan absent du manifeste, ou l\'inverse, est refusé', (t) => {
  const root = copy(t)
  edit(root, `${DOSSIER}/08-plan-evaluation-et-recette.md`, (s) => s.replace('| TEST-46 |', '| TEST-47 |'))
  const errors = checkDossier(root)
  assert.ok(errors.includes('TEST-47 : dans le plan (08), absent du manifeste'))
  assert.ok(errors.includes('TEST-46 : dans le manifeste, absent du plan (08)'))
})

test('un cas d\'essai en double dans le manifeste est refusé', (t) => {
  const root = copy(t)
  const m = manifest(root)
  m.evaluation_tests.cases.push({ ...m.evaluation_tests.cases[0] })
  writeFileSync(join(root, MANIFEST), JSON.stringify(m, null, 2))
  assert.ok(checkDossier(root).includes(`${MANIFEST} : cas TEST-01 en double`))
})

test('un chantier du manifeste absent du registre est refusé', (t) => {
  const root = copy(t)
  const m = manifest(root)
  m.issues.new_children.push({ key: 'DOS-99', number: 999, priority: 'P2' })
  writeFileSync(join(root, MANIFEST), JSON.stringify(m, null, 2))
  assert.ok(checkDossier(root).includes(`${DOSSIER}/14-registre-issues.md : chantier #999 (DOS-99) du manifeste absent du registre`))
})

test('un manifeste illisible est refusé', (t) => {
  const root = copy(t)
  writeFileSync(join(root, MANIFEST), '{ pas du JSON')
  assert.match(checkDossier(root)[0], /13-manifeste-evaluation\.json : JSON illisible/)
})

test('un argument inconnu sort en code 2', () => {
  const res = spawnSync(process.execPath, [script, '--inconnu'], { encoding: 'utf8' })
  assert.equal(res.status, 2)
  assert.match(res.stderr, /usage/)
})
