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
//   - chaque chantier enfant du manifeste figure dans le registre des issues (14) ;
//   - le candidat (`candidate.version`, `tag`, `source_commit`) est vide, ou inscrit en entier, comme chaque
//     candidat qu'il a remplacé (`candidate.replaced_candidates`) ;
//   - la couverture des essais (20) tient : tests cités présents, résultats adossés à une fiche, tableaux à
//     jour (tools/cspn/couverture.mjs). Dès qu'une date de gel est inscrite, la revue de gel doit passer.
//
//   node tools/cspn/dossier.mjs --check   # contrôle, code 1 et liste des écarts sinon
//   node tools/cspn/dossier.mjs --write   # recalcule tableaux de couverture, empreintes et tailles du manifeste
//   node tools/cspn/dossier.mjs --gel     # revue de gel : code 1 tant qu'une fonction revendiquée n'est pas prouvée
//   node tools/cspn/dossier.mjs --candidat --version 1.2.4 --commit <sha complet> [--remplace 1.2.3] [--simulation]
//                                         # inscrit le candidat décidé par l'éditeur (code 1 : refus, rien n'est écrit)
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, posix, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

import { PublishError } from '../release/errors.mjs'
import { COMMIT } from '../release/verifier-dist.mjs'
import { assertNotRetired, loadRetired, VERSION } from '../release/versions-retirees.mjs'
import { checkCoverage, freezeReview, proofFiles, refreshCoverage } from './couverture.mjs'

export const DOSSIER = 'docs/certification/cspn'
export const MANIFEST = `${DOSSIER}/13-manifeste-evaluation.json`
const PLAN = `${DOSSIER}/08-plan-evaluation-et-recette.md`
const REGISTER = `${DOSSIER}/14-registre-issues.md`

const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex')

/** Documents du dossier et fiches de preuve (chemins depuis la racine du dépôt, triés), manifeste exclu. */
export function dossierFiles (root) {
  return readdirSync(join(root, DOSSIER), { withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => `${DOSSIER}/${e.name}`)
    .filter((path) => path !== MANIFEST)
    .concat(proofFiles(root).filter((path) => !path.endsWith('/')))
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

const CANDIDATE_FIELDS = ['version', 'tag', 'source_commit']

/** Ce qui manque ou se contredit dans une désignation (version, étiquette, commit), ou `null`. */
function designationError (c) {
  const missing = CANDIDATE_FIELDS.filter((f) => c?.[f] == null)
  if (missing.length > 0) return `inscription incomplète, ${missing.join(' et ')} absent`
  if (!VERSION.test(c.version)) return `version ${JSON.stringify(c.version)} invalide`
  if (c.tag !== `v${c.version}`) return `étiquette ${JSON.stringify(c.tag)} différente de la version`
  if (!COMMIT.test(c.source_commit)) return `commit ${JSON.stringify(c.source_commit)} incomplet`
  return null
}

function checkCandidate (manifest, errors) {
  const c = manifest.candidate
  if (!c || typeof c !== 'object') {
    errors.push(`${MANIFEST} : objet « candidate » absent`)
    return
  }
  const wrong = (what) => errors.push(`${MANIFEST} : candidat, ${what} (s'inscrit par node tools/cspn/dossier.mjs --candidat, jamais à la main)`)
  const empty = CANDIDATE_FIELDS.every((f) => c[f] == null)
  const error = empty ? null : designationError(c)
  if (error) wrong(error)
  const trace = c.replaced_candidates ?? []
  if (!Array.isArray(trace)) {
    wrong('trace des candidats remplacés qui n\'est pas une liste')
    return
  }
  if (empty && trace.length > 0) wrong('trace de candidats remplacés, mais sans candidat')
  for (const [n, replaced] of trace.entries()) {
    const e = designationError(replaced)
    if (e) wrong(`trace n° ${n + 1} des candidats remplacés : ${e}`)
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
    checkCandidate(manifest, errors)
    checkCoverage(root, manifest, errors)
  }
  checkLinks(root, errors)
  return errors
}

/**
 * Réécrit les tableaux de couverture, puis recalcule empreinte et taille de chaque document du dossier dans
 * le manifeste. Un document nouveau est ajouté avec le statut `draft_not_approved` ; un document disparu est retiré. Statuts conservés.
 */
export function refreshManifest (root) {
  const file = join(root, MANIFEST)
  const manifest = JSON.parse(readFileSync(file, 'utf8'))
  refreshCoverage(root, manifest)
  const previous = new Map((manifest.documents ?? []).map((d) => [d.path, d]))
  manifest.documents = dossierFiles(root).map((path) => {
    const bytes = readFileSync(join(root, path))
    return { ...previous.get(path), path, sha256: sha256(bytes), bytes: bytes.length, status: previous.get(path)?.status ?? 'draft_not_approved' }
  })
  writeFileSync(file, `${JSON.stringify(manifest, null, 2)}\n`)
  return manifest.documents
}

/** Remplace le fichier d'un coup : interrompue, l'écriture laisse l'ancien contenu entier. */
function replaceFile (file, content) {
  const temporary = `${file}.tmp`
  try {
    writeFileSync(temporary, content, { flag: 'wx' })
    renameSync(temporary, file)
  } catch (error) {
    // EEXIST : ce fichier provisoire n'est pas le nôtre, il reste en place.
    if (error.code !== 'EEXIST') rmSync(temporary, { force: true })
    throw new PublishError(`écriture impossible, ${MANIFEST} n'est pas modifié : ${error.message}`)
  }
}

/**
 * Refuse un commit qui n'est pas celui de cette version. L'étiquette est exigée : les commits qui suivent une
 * montée de version portent le même numéro, elle seule désigne le bon, et le manifeste la cite.
 */
function checkCommit (root, version, commit) {
  const git = (...args) => {
    const r = spawnSync('git', ['-C', root, ...args], { encoding: 'utf8' })
    if (r.error) throw new PublishError(`git indisponible : ${r.error.message}`)
    return { ok: r.status === 0, out: r.stdout.trim() }
  }
  if (git('cat-file', '-t', commit).out !== 'commit') throw new PublishError(`commit ${commit} absent de ce dépôt`)
  // Source de la version du produit : tools/release/version.mjs, qui garantit qu'elle est la même partout.
  const source = git('show', `${commit}:apps/console/package.json`)
  const actual = source.ok ? JSON.parse(source.out).version : 'inconnue'
  if (actual !== version) throw new PublishError(`le commit ${commit} porte la version ${actual}, pas ${version}`)
  if (!git('merge-base', '--is-ancestor', commit, 'HEAD').ok) throw new PublishError(`commit ${commit} absent de l'historique de la branche courante`)
  const tagged = git('rev-parse', '--verify', '--quiet', `refs/tags/v${version}^{commit}`)
  if (!tagged.ok) throw new PublishError(`étiquette v${version} absente de ce clone, commit non vérifiable : la récupérer du dépôt de référence (git fetch <dépôt> tag v${version})`)
  if (tagged.out !== commit) throw new PublishError(`étiquette v${version} posée sur un autre commit (${tagged.out})`)
}

/**
 * Inscrit dans le manifeste le candidat décidé par l'éditeur (issue #75) : `version`, `tag` et `source_commit`,
 * rien d'autre. Le gel, sa date, les artefacts et le périmètre restent des décisions et des pièces à part.
 *
 * Un candidat déjà inscrit ne se remplace qu'en nommant sa version (`replaces`) ; l'ancien est alors ajouté à
 * `replaced_candidates`, liste qui ne fait que s'allonger. Un retour arrière est un remplacement comme un autre.
 *
 * Un refus lève `PublishError` sans rien écrire. Rend `{ changes, replaced }` : `changes` est vide si ce candidat
 * est déjà inscrit, `replaced` est l'ancien candidat ou `null`.
 */
export function inscribeCandidate (root, { version, commit, replaces, simulate = false }) {
  if (!VERSION.test(version)) throw new PublishError(`version ${JSON.stringify(version)} invalide : 1.2.3 attendue, sans « v »`)
  if (!COMMIT.test(commit)) throw new PublishError(`commit complet de 40 caractères attendu, reçu ${JSON.stringify(commit)}`)
  if (replaces === version) throw new PublishError(`--remplace ${replaces} : version identique à celle à inscrire`)
  assertNotRetired(version, loadRetired())
  checkCommit(root, version, commit)
  const errors = checkDossier(root)
  if (errors.length > 0) throw new PublishError(`dossier incohérent, candidat non inscrit :\n- ${errors.join('\n- ')}`)

  const file = join(root, MANIFEST)
  const manifest = JSON.parse(readFileSync(file, 'utf8'))
  const { candidate } = manifest
  const wanted = { version, tag: `v${version}`, source_commit: commit }
  const current = candidate.version == null ? null : Object.fromEntries(CANDIDATE_FIELDS.map((f) => [f, candidate[f]]))
  const trace = candidate.replaced_candidates ?? []
  const changes = CANDIDATE_FIELDS.filter((f) => candidate[f] !== wanted[f])
    .map((field) => ({ field, from: candidate[field] ?? null, to: wanted[field] }))
  if (changes.length === 0) {
    if (replaces !== undefined && trace.at(-1)?.version !== replaces) throw new PublishError(`${version} est déjà inscrit, mais la trace ne dit pas qu'il a remplacé ${replaces}`)
    return { changes, replaced: null }
  }
  if (!current && replaces !== undefined) throw new PublishError(`aucun candidat inscrit : ${replaces} ne peut pas être remplacé`)
  if (current && replaces === undefined) {
    const how = current.version === version ? '' : `. Pour le remplacer, le nommer : --remplace ${current.version}`
    throw new PublishError(`un autre candidat est déjà inscrit : ${current.version}, commit ${current.source_commit}${how}`)
  }
  if (current && replaces !== current.version) throw new PublishError(`le candidat inscrit est ${current.version}, pas ${replaces}`)
  if (!simulate) {
    Object.assign(candidate, wanted)
    if (current) candidate.replaced_candidates = [...trace, current]
    replaceFile(file, `${JSON.stringify(manifest, null, 2)}\n`)
  }
  return { changes, replaced: current }
}

const USAGE = `usage : node tools/cspn/dossier.mjs --check | --write | --gel
        node tools/cspn/dossier.mjs --candidat --version <x.y.z> --commit <sha complet> [--remplace <x.y.z>] [--simulation]`

const CANDIDATE_OPTIONS = { '--version': 'version', '--commit': 'commit', '--remplace': 'replaces' }

/** Options de `--candidat`, ou `null` si l'une est absente, inconnue ou répétée. */
function candidateOptions (args) {
  const options = {}
  for (let i = 0; i < args.length; i++) {
    const key = Object.hasOwn(CANDIDATE_OPTIONS, args[i]) ? CANDIDATE_OPTIONS[args[i]] : null
    if (args[i] === '--simulation' && !options.simulate) options.simulate = true
    else if (key && !(key in options) && args[i + 1] && !args[i + 1].startsWith('--')) options[key] = args[++i]
    else return null
  }
  return options.version && options.commit ? options : null
}

/** Rend le code de sortie : 0 réussite, 1 écart ou refus, 2 mauvais usage. */
function main (root, [mode, ...rest]) {
  if (mode === '--write' && rest.length === 0) {
    const docs = refreshManifest(root)
    console.log(`${MANIFEST} : ${docs.length} documents recalculés`)
    return 0
  }
  if (mode === '--check' && rest.length === 0) {
    const errors = checkDossier(root)
    if (errors.length > 0) {
      for (const e of errors) console.error(`✗ ${e}`)
      console.error(`dossier CSPN : ${errors.length} écart(s)`)
      return 1
    }
    console.log('dossier CSPN : cohérent')
    return 0
  }
  if (mode === '--gel' && rest.length === 0) {
    const errors = checkDossier(root)
    if (errors.length === 0) errors.push(...freezeReview(root))
    if (errors.length > 0) {
      for (const e of errors) console.error(`✗ ${e}`)
      console.error(`revue de gel : refusée, ${errors.length} point(s) à lever`)
      return 1
    }
    console.log('revue de gel : chaque fonction revendiquée est prouvée sur le candidat. Le gel reste une décision humaine.')
    return 0
  }
  const options = mode === '--candidat' ? candidateOptions(rest) : null
  if (!options) {
    console.error(USAGE)
    return 2
  }
  const { changes, replaced } = inscribeCandidate(root, options)
  for (const { field, from, to } of changes) console.log(`${field} : ${JSON.stringify(from)} → ${JSON.stringify(to)}`)
  if (replaced) {
    console.log(`trace de l'ancien candidat : ${replaced.version}, commit ${replaced.source_commit}`)
    console.log(`retour arrière : node tools/cspn/dossier.mjs --candidat --version ${replaced.version} --commit ${replaced.source_commit} --remplace ${options.version}`)
  }
  if (changes.length === 0) console.log(`candidat ${options.version} déjà inscrit : rien à changer`)
  else console.log(options.simulate ? "simulation, rien n'est écrit" : `candidat inscrit dans ${MANIFEST}`)
  console.log('Cette inscription désigne une version : elle ne vaut ni gel, ni attestation, ni accord de publication.')
  return 0
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    process.exitCode = main(fileURLToPath(new URL('../..', import.meta.url)), process.argv.slice(2))
  } catch (error) {
    if (!(error instanceof PublishError)) throw error
    console.error(`✗ ${error.message}`)
    process.exitCode = 1
  }
}
