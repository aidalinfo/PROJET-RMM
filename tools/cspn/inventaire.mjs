// Inventaire des composants par artefact livré (issue #74, docs/certification/cspn/19-inventaire-et-sbom.md).
//
// Ce script ne résout AUCUNE dépendance : les tables de docs/certification/cspn/inventaire/ ont été relevées
// sur les constructions et les artefacts d'une version précise (méthode : document 19 § 3). Il les contrôle,
// les compare à un artefact réel et en tire une SBOM. Le format retenu est CycloneDX (§ 2) ; SPDX
// sort de la même table si le laboratoire le demande.
//
//   node tools/cspn/inventaire.mjs --check                                  # tables, décomptes, SBOM attendues
//   node tools/cspn/inventaire.mjs --write                                  # recalcule décomptes et empreintes
//   node tools/cspn/inventaire.mjs sbom <artefact> cyclonedx|spdx            # SBOM sur la sortie standard
//   node tools/cspn/inventaire.mjs comparer <artefact> <binaire | racine d'image extraite>
//
// `comparer` échoue si l'artefact contient un composant absent de la portée « execution ». L'inverse n'est
// pas une erreur : un crate sans chemin de source dans le binaire n'y laisse aucune trace (borne inférieure).
import { createHash } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { basename, join, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

export const INVENTORY = 'docs/certification/cspn/inventaire'
const MANIFEST = 'docs/certification/cspn/13-manifeste-evaluation.json'
export const COLUMNS = ['portee', 'type', 'nom', 'version', 'licence', 'source', 'empreinte', 'preuve', 'note']
const SCOPES = ['execution', 'construction', 'tests', 'non-embarque']
const EVIDENCE = ['constate', 'compile', 'resolu', 'lu']
const UNKNOWN_LICENSE = 'non relevée'
const HASH_LENGTH = { sha1: 40, sha256: 64, sha512: 128 }
const HASH_NAMES = { sha1: ['SHA-1', 'SHA1'], sha256: ['SHA-256', 'SHA256'], sha512: ['SHA-512', 'SHA512'] }

const sha256 = (data) => createHash('sha256').update(data).digest('hex')
const byCodeUnit = (a, b) => (a < b ? -1 : a > b ? 1 : 0)
const sortKey = (r) => [SCOPES.indexOf(r.portee), r.type, r.nom, r.version].join('\t')
const component = (r) => `${r.type} ${r.nom} ${r.version}`

/** Lit une table : lignes et liste des écarts (vide si elle est bien formée). */
export function parseTable (text, file = '') {
  const errors = []
  const lines = text.split('\n')
  if (lines.at(-1) === '') lines.pop()
  if (lines[0] !== COLUMNS.join('\t')) return { rows: [], errors: [`${file} : en-tête inattendu`] }
  const rows = []
  const seen = new Set()
  let previous = null
  lines.slice(1).forEach((line, i) => {
    const at = `${file}:${i + 2}`
    const cells = line.split('\t')
    if (cells.length !== COLUMNS.length) {
      errors.push(`${at} : ${cells.length} colonnes au lieu de ${COLUMNS.length}`)
      return
    }
    const r = Object.fromEntries(COLUMNS.map((c, n) => [c, cells[n]]))
    if (!SCOPES.includes(r.portee)) errors.push(`${at} : portée inconnue « ${r.portee} »`)
    if (!EVIDENCE.includes(r.preuve)) errors.push(`${at} : preuve inconnue « ${r.preuve} »`)
    for (const c of ['type', 'nom', 'version', 'licence', 'source']) if (!r[c]) errors.push(`${at} : ${c} vide`)
    if (r.empreinte) {
      const [alg, hex] = r.empreinte.split(':')
      if (!HASH_LENGTH[alg] || !new RegExp(`^[0-9a-f]{${HASH_LENGTH[alg]}}$`).test(hex ?? '')) errors.push(`${at} : empreinte mal formée`)
    }
    if (r.portee === 'non-embarque' && !r.note) errors.push(`${at} : ${r.nom} non embarqué sans justification`)
    const id = `${r.portee} ${component(r)}`
    if (seen.has(id)) errors.push(`${at} : ${id} en double`)
    seen.add(id)
    const key = sortKey(r)
    if (previous !== null && byCodeUnit(previous, key) > 0) errors.push(`${at} : ordre non respecté (${r.nom})`)
    previous = key
    rows.push(r)
  })
  return { rows, errors }
}

export function formatTable (rows) {
  const sorted = [...rows].sort((a, b) => byCodeUnit(sortKey(a), sortKey(b)))
  return `${COLUMNS.join('\t')}\n${sorted.map((r) => COLUMNS.map((c) => r[c] ?? '').join('\t')).join('\n')}\n`
}

/**
 * Expression SPDX, ou null si le texte relevé n'en est pas une (jamais devinée). Cargo admet encore
 * l'ancienne écriture `MIT/Apache-2.0`, qui veut dire OR. Debian a ses propres noms courts (`GPL-2+`,
 * `Expat`) : ils ressortent tels quels dans la SBOM, comme noms et non comme identifiants SPDX.
 */
export function licenseExpression (text, type = '') {
  if (type.startsWith('deb')) return null
  const expr = text.replace(/\s*\/\s*/g, ' OR ')
  const token = '\\(*[A-Za-z0-9][A-Za-z0-9.+-]*\\)*'
  return new RegExp(`^${token}(?: (?:AND|OR|WITH) ${token})*$`).test(expr) ? expr : null
}

// --- SBOM -------------------------------------------------------------------------------------------

function cyclonedx (artefact, rows) {
  const hash = (e) => (e ? { hashes: [{ alg: HASH_NAMES[e.split(':')[0]][0], content: e.split(':')[1] }] } : {})
  const licenses = (r) => {
    const expression = licenseExpression(r.licence, r.type)
    if (expression) return { licenses: [{ expression }] }
    return r.licence === UNKNOWN_LICENSE ? {} : { licenses: [{ license: { name: r.licence } }] }
  }
  return {
    bomFormat: 'CycloneDX',
    specVersion: '1.6',
    version: 1,
    metadata: {
      timestamp: artefact.date,
      component: {
        type: artefact.type ?? 'application',
        'bom-ref': artefact.id,
        name: artefact.nom,
        version: artefact.version,
        ...hash(`sha256:${artefact.sha256}`),
      },
    },
    components: rows.map((r) => ({
      type: r.type === 'donnees' ? 'data' : r.type === 'outil' ? 'application' : 'library',
      'bom-ref': `${r.portee}/${component(r)}`,
      name: r.nom,
      version: r.version,
      scope: r.portee === 'execution' ? 'required' : 'excluded',
      ...hash(r.empreinte),
      ...licenses(r),
      ...(r.source.startsWith('pkg:') ? { purl: r.source } : { externalReferences: [{ type: 'distribution', url: r.source }] }),
      properties: [
        { name: 'rmm:portee', value: r.portee },
        { name: 'rmm:preuve', value: r.preuve },
        ...(r.note ? [{ name: 'rmm:note', value: r.note }] : []),
      ],
    })),
  }
}

function spdx (artefact, rows) {
  const checksums = (e) => (e ? { checksums: [{ algorithm: HASH_NAMES[e.split(':')[0]][1], checksumValue: e.split(':')[1] }] } : {})
  const root = 'SPDXRef-artefact'
  const id = (i) => `SPDXRef-composant-${i + 1}`
  const relation = { construction: 'BUILD_DEPENDENCY_OF', tests: 'TEST_DEPENDENCY_OF' }
  return {
    spdxVersion: 'SPDX-2.3',
    dataLicense: 'CC0-1.0',
    SPDXID: 'SPDXRef-DOCUMENT',
    name: `${artefact.id} ${artefact.version}`,
    documentNamespace: `https://github.com/pulsemyit/Palmi/sbom/${artefact.id}/${artefact.version}/${artefact.sha256}`,
    creationInfo: { created: artefact.date, creators: ['Tool: tools/cspn/inventaire.mjs'] },
    packages: [
      {
        SPDXID: root, name: artefact.nom, versionInfo: artefact.version, downloadLocation: 'NOASSERTION', filesAnalyzed: false,
        ...checksums(`sha256:${artefact.sha256}`),
      },
      ...rows.map((r, i) => ({
        SPDXID: id(i),
        name: r.nom,
        versionInfo: r.version,
        downloadLocation: r.source.startsWith('pkg:') ? 'NOASSERTION' : r.source,
        filesAnalyzed: false,
        licenseConcluded: 'NOASSERTION',
        licenseDeclared: licenseExpression(r.licence, r.type) ?? 'NOASSERTION',
        ...(licenseExpression(r.licence, r.type) || r.licence === UNKNOWN_LICENSE ? {} : { licenseComments: `Licence relevée : ${r.licence}` }),
        ...checksums(r.empreinte),
        ...(r.source.startsWith('pkg:')
          ? { externalRefs: [{ referenceCategory: 'PACKAGE-MANAGER', referenceType: 'purl', referenceLocator: r.source }] }
          : {}),
        ...(r.note ? { comment: r.note } : {}),
      })),
    ],
    relationships: [
      { spdxElementId: 'SPDXRef-DOCUMENT', relationshipType: 'DESCRIBES', relatedSpdxElement: root },
      ...rows.map((r, i) => (relation[r.portee]
        ? { spdxElementId: id(i), relationshipType: relation[r.portee], relatedSpdxElement: root }
        : { spdxElementId: root, relationshipType: 'CONTAINS', relatedSpdxElement: id(i) })),
    ],
  }
}

/** SBOM d'un artefact, reproductible à l'octet. Les composants non embarqués n'y figurent pas. */
export function sbom (artefact, rows, format) {
  const generate = { cyclonedx, spdx }[format]
  if (!generate) throw new Error(`format inconnu : ${format} (cyclonedx ou spdx)`)
  return `${JSON.stringify(generate(artefact, rows.filter((r) => r.portee !== 'non-embarque')), null, 2)}\n`
}

// --- Relevé d'un artefact ---------------------------------------------------------------------------

const PNPM_PATH = /node_modules\/\.pnpm\/([^/\n]+)\/node_modules\/((?:@[^/\n]+\/)?[^/\n]+)/g

/** Nom et version d'un paquet d'après son chemin dans le magasin pnpm (`@a+b@1.0.0_pairs/node_modules/@a/b`). */
function pnpmPackages (text, seen) {
  for (const [, dir, name] of text.matchAll(PNPM_PATH)) {
    const version = dir.slice(name.replace('/', '+').length + 1).match(/^\d[^(_]*/)?.[0]
    if (version) seen.add(`npm ${name} ${version}`)
  }
}

function observeBinary (bytes, seen) {
  const text = bytes.toString('latin1')
  const crate = /registry[\\/]src[\\/][^\\/\0]+[\\/]([A-Za-z0-9_-]+?)-(\d+\.\d+\.\d+(?:[-+][A-Za-z0-9.+-]+)?)[\\/]/g
  for (const [, name, version] of text.matchAll(crate)) seen.add(`cargo ${name} ${version}`)
  // Crates livrés précompilés avec la bibliothèque standard Rust : /rust/deps/<crate>-<version>/…
  const std = /\/rust\/deps[\\/]([A-Za-z0-9_-]+?)-(\d+\.\d+\.\d+)[\\/]/g
  for (const [, name, version] of text.matchAll(std)) seen.add(`std-rust ${name} ${version}`)
  // runtime/debug.BuildInfo : une ligne `dep` par module, suivie de `=>` s'il est remplacé.
  const modules = text.match(/path\t[^\n\0]+\nmod\t[^\n\0]+\n(?:(?:dep|=>)\t[^\n\0]+\n)+/)?.[0].split('\n') ?? []
  modules.forEach((line, i) => {
    const [kind, name, version] = line.split('\t')
    if (kind === '=>' || (kind === 'dep' && !modules[i + 1]?.startsWith('=>'))) seen.add(`go ${name} ${version}`)
  })
}

function observeStanzas (text, type, seen) {
  for (const stanza of text.split(/\n\n+/)) {
    const field = (name) => stanza.match(new RegExp(`^${name}: ?(.+)$`, 'm'))?.[1]
    const [name, version] = type === 'apk' ? [field('P'), field('V')] : [field('Package'), field('Version')]
    if (type === 'deb' && /deinstall|not-installed/.test(field('Status') ?? '')) continue
    if (name && version) seen.add(`${type} ${name} ${version}`)
    // Sources liées statiquement dans un binaire du paquet : invisibles dans la liste des paquets installés.
    for (const [, source, v] of (type === 'deb' && field('Static-Built-Using') || '').matchAll(/([^\s,]+) \(= ([^)]+)\)/g)) seen.add(`deb-statique ${source} ${v}`)
  }
}

/** Composants visibles dans un binaire, ou dans la racine extraite d'une image (« type nom version »). */
export function observe (path) {
  const seen = new Set()
  const visit = (file) => {
    const p = file.split(sep).join('/')
    if (/\/var\/lib\/dpkg\/(status|status\.d\/[^/]+)$/.test(p) && !p.endsWith('.md5sums')) return observeStanzas(readFileSync(file, 'utf8'), 'deb', seen)
    if (p.endsWith('/lib/apk/db/installed')) return observeStanzas(readFileSync(file, 'utf8'), 'apk', seen)
    if (/\/app\/.*node_modules\/.*package\.json$/.test(p)) {
      const { name, version } = JSON.parse(readFileSync(file, 'utf8'))
      if (name && version) seen.add(`npm ${name} ${version}`)
      return
    }
    if (/\/app\/.*\.map$/.test(p)) return pnpmPackages(JSON.parse(readFileSync(file, 'utf8')).sources.join('\n'), seen)
    if (/\/app\/scripts\/[^/]+\.mjs$/.test(p)) return pnpmPackages(readFileSync(file, 'utf8'), seen)
    const bytes = readFileSync(file)
    const magic = bytes.subarray(0, 4).toString('latin1')
    if (magic === '\x7fELF' || magic.startsWith('MZ')) observeBinary(bytes, seen)
  }
  const walk = (dir) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      if (e.isDirectory()) walk(join(dir, e.name))
      else if (e.isFile()) visit(join(dir, e.name))
    }
  }
  if (statSync(path).isDirectory()) walk(resolve(path))
  else visit(resolve(path))
  return seen
}

/** Confronte les composants vus à la portée « execution » de l'inventaire. */
export function compare (rows, seen) {
  const expected = new Set(rows.filter((r) => r.portee === 'execution').map(component))
  const observable = new Set(['cargo', 'std-rust', 'npm', 'go', 'deb', 'deb-statique', 'apk'])
  return {
    unexpected: [...seen].filter((c) => !expected.has(c)).sort(),
    confirmed: [...seen].filter((c) => expected.has(c)).sort(),
    unseen: [...expected].filter((c) => !seen.has(c) && observable.has(c.split(' ')[0])).sort(),
  }
}

// --- Index des artefacts ----------------------------------------------------------------------------

const readIndex = (root) => JSON.parse(readFileSync(join(root, INVENTORY, 'artefacts.json'), 'utf8'))
const readTable = (root, artefact) => readFileSync(join(root, INVENTORY, artefact.inventaire), 'utf8')
const readRows = (root, artefact) => parseTable(readTable(root, artefact), artefact.inventaire)
const readManifest = (root) => (existsSync(join(root, MANIFEST)) ? JSON.parse(readFileSync(join(root, MANIFEST), 'utf8')) : null)
const counts = (rows) => Object.fromEntries(SCOPES.map((s) => [s, rows.filter((r) => r.portee === s).length]))
const sbomHashes = (artefact, rows) => Object.fromEntries(['cyclonedx', 'spdx'].map((f) => [f, sha256(sbom(artefact, rows, f))]))

/** Écarts de l'inventaire engagé : manifeste → index → tables → décomptes et SBOM qu'on en tire. */
export function checkInventory (root) {
  if (!existsSync(join(root, INVENTORY, 'artefacts.json'))) return [`${INVENTORY}/artefacts.json : absent`]
  const errors = []
  const listed = readManifest(root)?.dependency_evidence?.sample_inventory?.index_sha256
  if (listed && listed !== sha256(readFileSync(join(root, INVENTORY, 'artefacts.json')))) errors.push(`${MANIFEST} : empreinte de l'index différente (inventaire.mjs --write)`)
  for (const artefact of readIndex(root).artefacts) {
    if (artefact.inventaire_sha256 !== sha256(readTable(root, artefact))) errors.push(`${artefact.id} : table modifiée depuis le relevé (inventaire.mjs --write)`)
    if (!/^[0-9a-f]{64}$/.test(artefact.sha256 ?? '')) errors.push(`${artefact.id} : empreinte de l'artefact absente ou mal formée`)
    const table = readRows(root, artefact)
    errors.push(...table.errors)
    const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
    if (!same(counts(table.rows), artefact.decompte)) errors.push(`${artefact.id} : décompte différent de la table (inventaire.mjs --write)`)
    if (!same(sbomHashes(artefact, table.rows), artefact.sbom_sha256)) errors.push(`${artefact.id} : empreinte de SBOM différente (inventaire.mjs --write)`)
  }
  return errors
}

function refreshInventory (root) {
  const index = readIndex(root)
  for (const artefact of index.artefacts) {
    const file = join(root, INVENTORY, artefact.inventaire)
    const { rows, errors } = readRows(root, artefact)
    if (rows.length === 0) throw new Error(errors.join('\n'))
    writeFileSync(file, formatTable(rows))
    artefact.inventaire_sha256 = sha256(readFileSync(file))
    artefact.decompte = counts(rows)
    artefact.sbom_sha256 = sbomHashes(artefact, rows)
  }
  const text = `${JSON.stringify(index, null, 2)}\n`
  writeFileSync(join(root, INVENTORY, 'artefacts.json'), text)
  const manifest = readManifest(root)
  if (!manifest?.dependency_evidence?.sample_inventory) return
  manifest.dependency_evidence.sample_inventory.index_sha256 = sha256(text)
  writeFileSync(join(root, MANIFEST), `${JSON.stringify(manifest, null, 2)}\n`)
}

function main ([command, id, argument]) {
  const root = fileURLToPath(new URL('../..', import.meta.url))
  if (command === '--write') refreshInventory(root)
  if (command === '--check' || command === '--write') {
    const errors = checkInventory(root)
    for (const e of errors) console.error(`✗ ${e}`)
    if (errors.length > 0) return 1
    console.log(`inventaire : ${readIndex(root).artefacts.length} artefacts cohérents`)
    return 0
  }
  const artefact = id && existsSync(join(root, INVENTORY, 'artefacts.json')) && readIndex(root).artefacts.find((a) => a.id === id)
  if (!artefact || !argument || !['sbom', 'comparer'].includes(command)) {
    console.error('usage : inventaire.mjs --check | --write | sbom <artefact> cyclonedx|spdx | comparer <artefact> <chemin>')
    return 2
  }
  const { rows } = readRows(root, artefact)
  if (command === 'sbom') {
    process.stdout.write(sbom(artefact, rows, argument))
    return 0
  }
  const { unexpected, confirmed, unseen } = compare(rows, observe(argument))
  if (confirmed.length === 0) {
    console.error(`${basename(argument)} : aucun composant reconnu, comparaison sans valeur`)
    return 1
  }
  for (const c of unexpected) console.error(`✗ ${c} : dans l'artefact, absent de la portée « execution »`)
  console.log(`${artefact.id} : ${confirmed.length} composants constatés, ${unexpected.length} inattendus, ${unseen.length} sans trace visible`)
  for (const c of unseen) console.log(`  sans trace : ${c}`)
  return unexpected.length > 0 ? 1 : 0
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main(process.argv.slice(2))
