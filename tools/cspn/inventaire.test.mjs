// Tests de tools/cspn/inventaire.mjs (job `dossier-cspn` de .seve/workflows/checks.yml) : inventaire engagé
// cohérent, SBOM reproductibles à l'octet, et comparaison à un artefact sur des fichiers témoins.
//
//   node --test tools/cspn/inventaire.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  checkInventory, compare, COLUMNS, INVENTORY, licenseExpression, observe, parseTable, sbom,
} from './inventaire.mjs'

const repo = fileURLToPath(new URL('../..', import.meta.url))

const row = (over) => ({
  portee: 'execution', type: 'cargo', nom: 'ring', version: '0.17.14', licence: 'Apache-2.0 AND ISC',
  source: 'pkg:cargo/ring@0.17.14', empreinte: `sha256:${'a'.repeat(64)}`, preuve: 'compile', note: '', ...over,
})
const table = (...rows) => `${COLUMNS.join('\t')}\n${rows.map((r) => COLUMNS.map((c) => r[c]).join('\t')).join('\n')}\n`

function tree (t, files) {
  const root = mkdtempSync(join(tmpdir(), 'rmm-inventaire-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(join(root, dirname(path)), { recursive: true })
    writeFileSync(join(root, path), content)
  }
  return root
}

test('l\'inventaire du dépôt est cohérent, SBOM comprises', () => {
  assert.deepEqual(checkInventory(repo), [])
})

test('parseTable refuse colonnes, portée, preuve, empreinte et doublons incorrects', () => {
  assert.equal(parseTable(table(row({}))).rows.length, 1)
  const errors = (...rows) => parseTable(table(...rows)).errors.join('\n')
  assert.match(errors(row({ portee: 'peut-être' })), /portée inconnue/)
  assert.match(errors(row({ preuve: 'sûr' })), /preuve inconnue/)
  assert.match(errors(row({ empreinte: 'sha256:abc' })), /empreinte mal formée/)
  assert.match(errors(row({ licence: '' })), /licence vide/)
  assert.match(errors(row({}), row({})), /en double/)
  assert.match(errors(row({ nom: 'zlib', source: 'pkg:cargo/zlib@1' }), row({})), /ordre/)
  assert.match(errors(row({ portee: 'non-embarque' })), /sans justification/)
  assert.match(parseTable('a\tb\n1\t2\n').errors.join(), /en-tête/)
})

test('licenseExpression normalise la barre oblique de Cargo et ne devine pas', () => {
  assert.equal(licenseExpression('MIT/Apache-2.0'), 'MIT OR Apache-2.0')
  assert.equal(licenseExpression('(MIT OR Apache-2.0) AND Unicode-3.0'), '(MIT OR Apache-2.0) AND Unicode-3.0')
  assert.equal(licenseExpression('non relevée'), null)
  assert.equal(licenseExpression('Public Domain'), null)
  assert.equal(licenseExpression('GPL-2+', 'deb'), null)
})

test('observe relève les crates par leurs chemins de sources, dans les deux écritures', (t) => {
  const root = tree(t, {
    'agent.exe': 'MZ\0/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/ring-0.17.14/src/a.rs\0'
      + 'registry\\src\\index.crates.io-1949cf8c6b5b557f\\toml_edit-0.22.27\\src\\lib.rs\0'
      + '/rust/deps\\hashbrown-0.17.1\\src\\raw.rs\0',
  })
  assert.deepEqual([...observe(join(root, 'agent.exe'))].sort(), [
    'cargo ring 0.17.14', 'cargo toml_edit 0.22.27', 'std-rust hashbrown 0.17.1',
  ])
})

test('observe lit les modules Go, y compris remplacés, inscrits dans un binaire', (t) => {
  const root = tree(t, {
    'usr/bin/caddy': '\x7fELF\0path\trmm/caddy\nmod\trmm/caddy\t(devel)\t\n'
      + 'dep\texample.org/a\tv1.2.3\th1:x=\ndep\texample.org/b\tv1.0.0\n=>\texample.org/c\tv2.0.0\th1:y=\nbuild\tGOOS=linux\n\0',
  })
  assert.deepEqual([...observe(root)].sort(), ['go example.org/a v1.2.3', 'go example.org/c v2.0.0'])
})

test('observe lit dpkg (status et status.d), apk, node_modules, cartes de source et scripts empaquetés', (t) => {
  const root = tree(t, {
    'var/lib/dpkg/status': 'Package: libc6\nStatus: install ok installed\nVersion: 2.41-12\n\n'
      + 'Package: sqv\nVersion: 1.3.0-3+b2\nStatic-Built-Using: rust-a (= 1.0-1), rust-b (= 2.0-1)\n\nPackage: retire\nStatus: deinstall ok config-files\nVersion: 1\n',
    'var/lib/dpkg/status.d/zlib1g': 'Package: zlib1g\nVersion: 1:1.3\n',
    'lib/apk/db/installed': 'C:Q1\nP:musl\nV:1.2.6-r3\n\nP:busybox\nV:1.37.0-r31\n',
    'app/.output/server/node_modules/@a/b/package.json': '{"name":"@a/b","version":"1.0.0"}',
    'app/.output/server/node_modules/c/dist/package.json': '{"type":"module"}',
    'app/.output/server/chunks/x.mjs.map': JSON.stringify({
      sources: ['../../node_modules/.pnpm/@x+y@2.0.0_abc/node_modules/@x/y/i.js', '../app/page.vue'],
    }),
    'app/scripts/cli.mjs': '// ../../node_modules/.pnpm/pg@8.23.1/node_modules/pg/lib/index.js\n',
  })
  assert.deepEqual([...observe(root)].sort(), [
    'apk busybox 1.37.0-r31', 'apk musl 1.2.6-r3', 'deb libc6 2.41-12', 'deb sqv 1.3.0-3+b2', 'deb zlib1g 1:1.3',
    'deb-statique rust-a 1.0-1', 'deb-statique rust-b 2.0-1',
    'npm @a/b 1.0.0', 'npm @x/y 2.0.0', 'npm pg 8.23.1',
  ])
})

test('compare : un composant vu mais absent de l\'inventaire est un écart, l\'inverse une borne', () => {
  const rows = [row({}), row({ nom: 'subtle', version: '2.6.1' }), row({ nom: 'cc', version: '1.11.3', portee: 'construction' })]
  const seen = new Set(['cargo ring 0.17.14', 'cargo rsa 0.9.10', 'cargo cc 1.11.3'])
  const res = compare(rows, seen)
  // `cc` est inventorié, mais en construction : le voir dans l'artefact contredit sa portée.
  assert.deepEqual(res.unexpected, ['cargo cc 1.11.3', 'cargo rsa 0.9.10'])
  assert.deepEqual(res.confirmed, ['cargo ring 0.17.14'])
  assert.deepEqual(res.unseen, ['cargo subtle 2.6.1'])
})

test('sbom : mêmes entrées, mêmes octets ; portées et licences traduites dans les deux formats', () => {
  const artefact = { id: 'temoin', nom: 'temoin.exe', version: '1.0.0', sha256: 'b'.repeat(64), date: '2026-12-23T00:00:00Z' }
  const rows = [
    row({}), row({ nom: 'cc', version: '1.11.3', portee: 'construction', source: 'pkg:cargo/cc@1.11.3', licence: 'MIT/Apache-2.0' }),
    row({ nom: 'rsa', version: '0.9.10', portee: 'non-embarque', source: 'pkg:cargo/rsa@0.9.10', note: 'optionnelle' }),
    row({ type: 'natif', nom: 'crt', version: '14.44', source: 'https://example.org/crt', empreinte: '', licence: 'non relevée' }),
    row({ type: 'deb', nom: 'dash', version: '0.5', source: 'pkg:deb/debian/dash@0.5', empreinte: '', licence: 'GPL-2+' }),
  ]
  const cdx = JSON.parse(sbom(artefact, rows, 'cyclonedx'))
  assert.equal(cdx.bomFormat, 'CycloneDX')
  assert.equal(sbom(artefact, rows, 'cyclonedx'), sbom(artefact, rows, 'cyclonedx'))
  assert.deepEqual(cdx.components.map((c) => [c.name, c.scope]), [['ring', 'required'], ['cc', 'excluded'], ['crt', 'required'], ['dash', 'required']])
  assert.deepEqual(cdx.components[1].licenses, [{ expression: 'MIT OR Apache-2.0' }])
  assert.equal(cdx.components[2].licenses, undefined)
  assert.equal(cdx.components[2].purl, undefined)
  assert.deepEqual(cdx.components[3].licenses, [{ license: { name: 'GPL-2+' } }])

  const spdx = JSON.parse(sbom(artefact, rows, 'spdx'))
  assert.equal(spdx.spdxVersion, 'SPDX-2.3')
  assert.deepEqual(spdx.relationships.map((r) => r.relationshipType), ['DESCRIBES', 'CONTAINS', 'BUILD_DEPENDENCY_OF', 'CONTAINS', 'CONTAINS'])
  assert.deepEqual([spdx.packages[4].licenseDeclared, spdx.packages[4].licenseComments], ['NOASSERTION', 'Licence relevée : GPL-2+'])
  assert.equal(new Set(spdx.packages.map((p) => p.SPDXID)).size, spdx.packages.length)
  assert.throws(() => sbom(artefact, rows, 'autre'), /format/)
})

test('checkInventory voit une table, une SBOM, un décompte ou un index qui ne correspond plus', (t) => {
  const index = JSON.parse(readFileSync(join(repo, INVENTORY, 'artefacts.json'), 'utf8'))
  const files = { [`${INVENTORY}/artefacts.json`]: JSON.stringify(index) }
  for (const a of index.artefacts) files[`${INVENTORY}/${a.inventaire}`] = readFileSync(join(repo, INVENTORY, a.inventaire), 'utf8')
  assert.deepEqual(checkInventory(tree(t, files)), [])
  const first = index.artefacts[0].inventaire
  const lines = files[`${INVENTORY}/${first}`].trimEnd().split('\n')
  // Première ligne de données : un composant livré. Une ligne « non-embarque » ne changerait pas la SBOM.
  assert.match(lines[1], /^execution\t/)
  files[`${INVENTORY}/${first}`] = `${lines.toSpliced(1, 1).join('\n')}\n`
  const errors = checkInventory(tree(t, files)).join('\n')
  assert.match(errors, /table modifiée/)
  assert.match(errors, /décompte/)
  assert.match(errors, /SBOM/)

  files[`${INVENTORY}/${first}`] = readFileSync(join(repo, INVENTORY, first), 'utf8')
  files['docs/certification/cspn/13-manifeste-evaluation.json'] = JSON.stringify({ dependency_evidence: { sample_inventory: { index_sha256: '0'.repeat(64) } } })
  assert.equal(checkInventory(tree(t, files)).length, 1)
  assert.match(checkInventory(tree(t, files))[0], /empreinte de l'index/)
})
