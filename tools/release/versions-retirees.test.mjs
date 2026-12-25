// Tests de tools/release/versions-retirees.mjs (job `version` de .seve/workflows/checks.yml, issue #75) :
// registre public des versions retirées, et refus d'une version retirée par publish-agents.mjs.
//
//   node --test tools/release/versions-retirees.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PublishError, plan } from './publish-agents.mjs'
import { assertNotRetired, loadRetired } from './versions-retirees.mjs'

const RETIRED = { version: '1.2.3', date: '2026-12-01', motif: 'régression au démarrage', remplacee_par: '1.2.4' }

function registry (t, content) {
  const dir = mkdtempSync(join(tmpdir(), 'rmm-retrait-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const file = join(dir, 'versions-retirees.json')
  writeFileSync(file, typeof content === 'string' ? content : JSON.stringify(content))
  return file
}

test('le registre du dépôt est lisible et valide', () => {
  assert.ok(Array.isArray(loadRetired()))
})

test('version retirée refusée avec son motif et sa remplaçante, avec ou sans « v »', () => {
  assert.throws(() => assertNotRetired('1.2.3', [RETIRED]), (e) => e instanceof PublishError && /1\.2\.3 retirée le 2026-12-01.*régression au démarrage.*1\.2\.4/.test(e.message))
  assert.throws(() => assertNotRetired('v1.2.3', [RETIRED]), PublishError)
  assert.doesNotThrow(() => assertNotRetired('1.2.4', [RETIRED]))
  assert.throws(() => assertNotRetired('1.2.3', [{ ...RETIRED, remplacee_par: null }]), /aucune version de remplacement/)
})

test('registre absent, illisible ou mal formé : erreur, jamais « rien de retiré »', (t) => {
  assert.throws(() => loadRetired('/nulle/part/versions-retirees.json'), PublishError)
  assert.throws(() => loadRetired(registry(t, '{')), PublishError)
  assert.throws(() => loadRetired(registry(t, {})), /versions/)
  const bad = (entry) => () => loadRetired(registry(t, { versions: [{ ...RETIRED, ...entry }] }))
  assert.throws(bad({ version: 'v1.2.3' }), /version/)
  assert.throws(bad({ date: '1er décembre' }), /date/)
  assert.throws(bad({ motif: ' ' }), /motif/)
  assert.throws(bad({ remplacee_par: undefined }), /remplacee_par/)
  assert.throws(() => loadRetired(registry(t, { versions: [RETIRED, RETIRED] })), /deux fois/)
  assert.throws(() => loadRetired(registry(t, { versions: [RETIRED, { ...RETIRED, version: '1.2.4', remplacee_par: '1.2.5' }] })), /1\.2\.4.*elle-même retirée/)
  assert.deepEqual(loadRetired(registry(t, { versions: [RETIRED] })), [RETIRED])
})

test('publish-agents : une version retirée est refusée par le plan, donc avant tout envoi', () => {
  const manifest = { version: '1.2.3', signed: false, files: [{ name: 'rmm-agent', path: 'bin/x/rmm-agent', kind: 'binary', arch: 'x86_64', sha256: '0'.repeat(64), size: 1, signed: false }] }
  const sources = { linux: { dir: 'l', manifest } }
  assert.equal(plan(sources).items.length, 1)
  assert.throws(() => plan(sources, { retired: [RETIRED] }), /1\.2\.3 retirée/)
})
