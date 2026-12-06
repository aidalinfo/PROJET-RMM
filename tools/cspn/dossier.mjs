// Cohérence du dossier préparatoire CSPN (docs/certification/cspn, issue #61), vérifiée à chaque
// `seve test` et à chaque gate (job `dossier-cspn` de .seve/workflows/checks.yml).
//
// Ce contrôle porte sur le DOSSIER, pas sur le produit : il ne prouve aucune fonction de sécurité. Il
// garantit que le dossier remis à un laboratoire reste lisible et identifiable :
//   - le manifeste (13-manifeste-evaluation.json) est un JSON valide ;
//   - chaque document du dossier y est listé, et seulement eux, avec son empreinte SHA-256 et sa taille
//     exactes (le manifeste s'exclut de sa propre liste, document_hash_policy) ;
//   - chaque lien relatif des documents Markdown mène à un fichier ou dossier du dépôt ;
//   - les cas d'essai du plan (08, lignes `| TEST-NN |`) et ceux du manifeste sont les mêmes ;
//   - chaque chantier enfant du manifeste figure dans le registre des issues (14).
//
//   node tools/cspn/dossier.mjs --check   # contrôle, code 1 et liste des écarts sinon
//   node tools/cspn/dossier.mjs --write   # recalcule empreintes et tailles des documents du manifeste
import { createHash } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, posix, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

export const DOSSIER = 'docs/certification/cspn'
export const MANIFEST = `${DOSSIER}/13-manifeste-evaluation.json`
const PLAN = `${DOSSIER}/08-plan-evaluation-et-recette.md`
const REGISTER = `${DOSSIER}/14-registre-issues.md`

const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex')

/** Documents du dossier (chemins depuis la racine du dépôt, triés), manifeste exclu. */
export function dossierFiles (root) {
  return readdirSync(join(root, DOSSIER), { withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => `${DOSSIER}/${e.name}`)
    .filter((path) => path !== MANIFEST)
    .sort()
}

function readManifest (root, errors) {
  try {
    return JSON.parse(readFileSync(join(root, MANIFEST), 'utf8'))
  } catch (err) {
    errors.push(`${MANIFEST} : JSON illisible (${err.message})`)
    return null
  }
}

function checkDocuments (root, manifest, errors) {
  if (!Array.isArray(manifest.documents)) {
    errors.push(`${MANIFEST} : champ « documents » absent ou qui n'est pas une liste`)
    return
  }
  const listed = new Set()
  for (const doc of manifest.documents) {
    if (listed.has(doc.path)) errors.push(`${MANIFEST} : ${doc.path} listé deux fois`)
    listed.add(doc.path)
    if (doc.path === MANIFEST) {
      errors.push(`${MANIFEST} : le manifeste ne doit pas se lister lui-même`)
      continue
    }
    // Le README du dépôt ou un fichier de code changent sans rapport avec le dossier : leurs empreintes
    // relèvent de `source_files`, figées au commit étudié, pas de la liste des documents.
    if (!doc.path?.startsWith(`${DOSSIER}/`)) {
      errors.push(`${MANIFEST} : ${doc.path} listé dans « documents » mais hors de ${DOSSIER}`)
      continue
    }
    const file = join(root, doc.path)
    if (!existsSync(file)) {
      errors.push(`${MANIFEST} : ${doc.path} listé mais absent du dépôt`)
      continue
    }
    const bytes = readFileSync(file)
    if (sha256(bytes) !== doc.sha256 || bytes.length !== doc.bytes) {
      errors.push(`${doc.path} : empreinte ou taille différente du manifeste (node tools/cspn/dossier.mjs --write)`)
    }
  }
  for (const path of dossierFiles(root)) {
    if (!listed.has(path)) errors.push(`${path} : document du dossier absent du manifeste (node tools/cspn/dossier.mjs --write)`)
  }
}

/** Cibles des liens Markdown `[texte](cible)`, sans les URL absolues, ancres seules ni courriels. */
export function relativeLinks (markdown) {
  const links = []
  for (const match of markdown.matchAll(/\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) {
    const target = match[1]
    if (/^[a-z][a-z0-9+.-]*:/i.test(target) || target.startsWith('#')) continue
    links.push(target.split('#')[0])
  }
  return links
}

function checkLinks (root, errors) {
  for (const path of dossierFiles(root).filter((p) => p.endsWith('.md'))) {
    const text = readFileSync(join(root, path), 'utf8')
    for (const target of relativeLinks(text)) {
      const resolved = resolve(root, dirname(path), decodeURI(target))
      const inside = relative(root, resolved)
      if (inside === '..' || inside.startsWith(`..${sep}`)) {
        errors.push(`${path} : lien ${target} hors du dépôt`)
      } else if (!existsSync(resolved)) {
        errors.push(`${path} : lien ${target} vers un chemin absent (${inside.split(sep).join(posix.sep)})`)
      }
    }
  }
}

function checkTests (root, manifest, errors) {
  const planIds = [...readFileSync(join(root, PLAN), 'utf8').matchAll(/^\|\s*(TEST-\d+)\s*\|/gm)].map((m) => m[1])
  const cases = manifest.evaluation_tests?.cases
  if (!Array.isArray(cases)) {
    errors.push(`${MANIFEST} : champ « evaluation_tests.cases » absent`)
    return
  }
  const manifestIds = cases.map((c) => c.id)
  for (const [where, ids] of [[PLAN, planIds], [MANIFEST, manifestIds]]) {
    const seen = new Set()
    for (const id of ids) {
      if (seen.has(id)) errors.push(`${where} : cas ${id} en double`)
      seen.add(id)
    }
  }
  for (const id of planIds) if (!manifestIds.includes(id)) errors.push(`${id} : dans le plan (08), absent du manifeste`)
  for (const id of manifestIds) if (!planIds.includes(id)) errors.push(`${id} : dans le manifeste, absent du plan (08)`)
}

function checkIssues (root, manifest, errors) {
  const register = readFileSync(join(root, REGISTER), 'utf8')
  const children = manifest.issues?.new_children
  if (!Array.isArray(children)) {
    errors.push(`${MANIFEST} : champ « issues.new_children » absent`)
    return
  }
  for (const child of children) {
    if (!new RegExp(`#${child.number}(?!\\d)`).test(register)) {
      errors.push(`${REGISTER} : chantier #${child.number} (${child.key}) du manifeste absent du registre`)
    }
  }
}

/** Liste des écarts du dossier (vide s'il est cohérent). */
export function checkDossier (root) {
  const errors = []
  if (!existsSync(join(root, DOSSIER)) || !statSync(join(root, DOSSIER)).isDirectory()) {
    return [`${DOSSIER} : dossier absent`]
  }
  const manifest = readManifest(root, errors)
  if (manifest) {
    checkDocuments(root, manifest, errors)
    checkTests(root, manifest, errors)
    checkIssues(root, manifest, errors)
  }
  checkLinks(root, errors)
  return errors
}

/**
 * Recalcule empreinte et taille de chaque document du dossier dans le manifeste. Un document nouveau
 * est ajouté avec le statut `draft_not_approved` ; un document disparu est retiré. Statuts conservés.
 */
export function refreshManifest (root) {
  const file = join(root, MANIFEST)
  const manifest = JSON.parse(readFileSync(file, 'utf8'))
  const previous = new Map((manifest.documents ?? []).map((d) => [d.path, d]))
  manifest.documents = dossierFiles(root).map((path) => {
    const bytes = readFileSync(join(root, path))
    return { ...previous.get(path), path, sha256: sha256(bytes), bytes: bytes.length, status: previous.get(path)?.status ?? 'draft_not_approved' }
  })
  writeFileSync(file, `${JSON.stringify(manifest, null, 2)}\n`)
  return manifest.documents
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = fileURLToPath(new URL('../..', import.meta.url))
  const mode = process.argv[2]
  if (mode === '--write') {
    const docs = refreshManifest(root)
    console.log(`${MANIFEST} : ${docs.length} documents recalculés`)
  } else if (mode === '--check') {
    const errors = checkDossier(root)
    if (errors.length > 0) {
      for (const e of errors) console.error(`✗ ${e}`)
      console.error(`dossier CSPN : ${errors.length} écart(s)`)
      process.exit(1)
    }
    console.log('dossier CSPN : cohérent')
  } else {
    console.error('usage : node tools/cspn/dossier.mjs --check | --write')
    process.exit(2)
  }
}
