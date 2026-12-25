// Couverture des essais du dossier CSPN (issue #78) : registre 20-couverture-des-essais.json, fiches de
// preuves/ et tableaux de 20-preuves-et-couverture.md. Appelé par tools/cspn/dossier.mjs.
//
// Quatre faits restent séparés, et aucun ne se déduit d'un autre :
//   - le test cité existe dans le dépôt (contrôlé ici, par son nom, dans son fichier) ;
//   - il a déjà réussi un jour (calculé depuis les fiches, jamais déclaré) ;
//   - il a réussi sur le candidat (fiche au commit du candidat, étape exécutée, pas reprise du cache) ;
//   - un tiers indépendant l'a jugé (fiche du CESTI).
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, posix } from 'node:path'

import { PublishError } from '../release/errors.mjs'

const DOSSIER = 'docs/certification/cspn'
export const REGISTRY = `${DOSSIER}/20-couverture-des-essais.json`
export const COVERAGE = `${DOSSIER}/20-preuves-et-couverture.md`
export const PROOFS = `${DOSSIER}/preuves`
const MANIFEST = `${DOSSIER}/13-manifeste-evaluation.json`
const PLAN = `${DOSSIER}/08-plan-evaluation-et-recette.md`
const TARGET = `${DOSSIER}/02-cible-de-securite.md`
/** Une fiche cite et résume ; un journal complet n'entre pas dans le dépôt. */
const MAX_PROOF_BYTES = 64 * 1024

const CLASSES = {
  existing_test: 'Test existant',
  test_to_complete: 'Test à compléter',
  system_recipe: 'Recette système',
  cesti: 'Essai du CESTI',
}
const RESULTS = { passed: 'Réussi', failed: 'Échoué', blocked: 'Bloqué', not_executed: 'Non exécuté' }
const PLATFORMS = { linux_amd64: 'Linux amd64', windows_x86_64: 'Windows x86_64' }
const PERFORMERS = ['editor', 'third_party', 'cesti']
/** Statut du manifeste (13), dérivé du registre. */
const MANIFEST_STATUS = { passed: 'passed_on_candidate', failed: 'failed_on_candidate', blocked: 'blocked', not_executed: 'not_executed_in_this_preparation' }
const RECIPE_TEXTS = ['configuration', 'executed_by', 'preconditions', 'method', 'expected', 'observed']
const SHA256 = /^[0-9a-f]{64}$/
const COMMIT = /^[0-9a-f]{40}$/
const DAY = /^\d{4}-\d{2}-\d{2}$/
/** Ce qu'une fiche publique ne doit jamais porter : le détail reste dans l'original, hors du dépôt. */
const SECRETS = [
  [/-----BEGIN [A-Z ]*PRIVATE KEY-----/, 'clé privée'],
  [/\beyJ[\w-]{8,}\.[\w-]{8,}\./, 'jeton JWT'],
  [/\b(?:sk|rk|whsec)_(?:live|test)?_?[A-Za-z0-9]{12,}/, 'clé de service'],
  [/:\/\/[^/\s:@"]+:[^/\s@"]+@/, 'identifiants dans une URL'],
  [/\b(?:password|passwd|secret|token|mot de passe)\s*[=:]\s*(?!\*{3}|<)[^\s"\\]{8,}/i, 'secret en clair'],
  [/[\w.+-]+@(?!example\.)[\w-]+\.[a-z]{2,}/i, 'adresse de courriel'],
]

const read = (root, path) => readFileSync(join(root, path), 'utf8')
const split = (ref) => { const at = ref.indexOf('::'); return at < 0 ? [ref, ''] : [ref.slice(0, at), ref.slice(at + 2)] }

export const loadRegistry = (root) => JSON.parse(read(root, REGISTRY))
/** Tests cités, par un cas ou par une fonction, sans doublon. */
export const citedRefs = (registry) => [...new Set([...registry.cases.flatMap((c) => c.tests), ...registry.functions.flatMap((f) => [...f.accept, ...f.refuse])])].sort()
/** Étapes dont le résultat dépend d'un état extérieur au dépôt : base d'avis, règles d'un outil. */
export const externalSteps = (registry) => [...new Set(registry.cases.flatMap((c) => c.external_steps ?? []))].sort()

/** Fichiers de preuves/, chemins depuis la racine du dépôt, triés. */
export function proofFiles (root) {
  if (!existsSync(join(root, PROOFS))) return []
  return readdirSync(join(root, PROOFS), { withFileTypes: true }).map((e) => `${PROOFS}/${e.name}${e.isFile() ? '' : '/'}`).sort()
}

/** Le test cité est-il déclaré dans son fichier ? Rend le motif du refus, ou `null`. */
export function missingTest (root, ref) {
  const [file, name] = split(ref)
  if (!name) return `${ref} : forme attendue « fichier::nom du test »`
  if (!existsSync(join(root, file))) return `${ref} : fichier absent`
  const source = read(root, file)
  if (file.endsWith('.rs')) {
    const lines = source.split('\n')
    const at = lines.findIndex((l) => new RegExp(`^\\s*(?:async )?fn ${name}\\(`).test(l))
    if (at < 0) return `${ref} : fonction absente du fichier`
    for (let i = at - 1; i >= 0 && /^\s*(#\[|\/\/)/.test(lines[i]); i--) if (/#\[(?:\w+::)*test\b/.test(lines[i])) return null
    return `${ref} : cette fonction n'est pas un test`
  }
  if (file.endsWith('.ts') || file.endsWith('.mjs')) {
    const quoted = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replaceAll("'", "\\\\?'")
    const found = new RegExp(`\\b(?:it|test)(?:\\.(\\w+))?(?:\\([^\\n]*\\))?\\(\\s*(['"\`])${quoted}\\2`).exec(source)
    if (!found) return `${ref} : test absent du fichier`
    return ['skip', 'todo', 'fails'].includes(found[1]) ? `${ref} : test sauté dans le fichier` : null
  }
  if (file.endsWith('.sh')) return source.includes(`"${name}"`) ? null : `${ref} : libellé absent du fichier`
  return `${ref} : type de fichier non pris en charge`
}

/** Fiches lisibles et complètes ; les écarts des autres vont dans `errors`. */
export function loadProofs (root, errors) {
  const proofs = []
  for (const path of proofFiles(root)) {
    if (path === `${PROOFS}/README.md`) continue
    const wrong = (what) => errors.push(`${path} : ${what}`)
    if (!path.endsWith('.json')) { wrong('seules des fiches JSON vont ici, jamais un journal, une capture ou une archive'); continue }
    const text = read(root, path)
    if (Buffer.byteLength(text) > MAX_PROOF_BYTES) wrong(`plus de ${MAX_PROOF_BYTES / 1024} Ko : une fiche cite et résume, l'original reste hors du dépôt`)
    for (const [pattern, what] of SECRETS) if (pattern.test(text)) wrong(`${what} : à expurger`)
    let proof
    try { proof = JSON.parse(text) } catch (error) { wrong(`JSON illisible (${error.message})`); continue }
    if (`${PROOFS}/${proof.id}.json` !== path) wrong(`identifiant ${JSON.stringify(proof.id)} différent du nom du fichier`)
    if (!COMMIT.test(proof.commit ?? '')) wrong('commit complet absent')
    if (proof.type === 'seve_run') {
      if (!proof.finished_at || !proof.steps || !proof.tests || !proof.logs) { wrong('fiche de run incomplète'); continue }
      for (const [job, streams] of Object.entries(proof.logs)) for (const s of Object.values(streams)) if (!SHA256.test(s.sha256 ?? '')) wrong(`journal ${job} sans empreinte`)
      for (const s of proof.steps) {
        if (!(s.log in proof.logs)) wrong(`étape « ${s.name} » sans journal`)
        if (s.status === 'proven' && !COMMIT.test(s.origin?.commit ?? '')) wrong(`étape « ${s.name} » reprise du cache sans son origine`)
      }
      for (const [ref, r] of Object.entries(proof.tests)) if (!proof.steps[r.step]) wrong(`${ref} sans étape`)
    } else if (proof.type === 'recipe') {
      for (const f of RECIPE_TEXTS) if (typeof proof[f] !== 'string' || proof[f].trim() === '') wrong(`champ « ${f} » vide`)
      if (!/^TEST-\d{2}$/.test(proof.case ?? '')) wrong('champ « case » invalide')
      if (!DAY.test(proof.date ?? '')) wrong('champ « date » invalide')
      if (!(proof.platform in PLATFORMS)) wrong(`plateforme ${JSON.stringify(proof.platform)} inconnue`)
      if (typeof proof.os !== 'string' || proof.os.trim() === '') wrong('champ « os » vide : système et version exacts')
      if (!PERFORMERS.includes(proof.performed_by)) wrong(`exécutant ${JSON.stringify(proof.performed_by)} inconnu`)
      if (!['passed', 'failed', 'blocked'].includes(proof.verdict)) wrong(`verdict ${JSON.stringify(proof.verdict)} inconnu`)
      for (const f of ['artifacts', 'originals']) {
        if (!Array.isArray(proof[f]) || proof[f].length === 0) wrong(`liste « ${f} » vide`)
        else for (const a of proof[f]) if (!a.name || !SHA256.test(a.sha256 ?? '')) wrong(`« ${f} » : nom et SHA-256 attendus`)
      }
    } else {
      wrong(`type ${JSON.stringify(proof.type)} inconnu`)
      continue
    }
    proofs.push(proof)
  }
  return proofs
}

const runs = (proofs, keep) => proofs.filter((p) => p.type === 'seve_run' && keep(p)).sort((a, b) => a.finished_at.localeCompare(b.finished_at))

/** Dernier résultat connu d'un test dans des fiches triées, ou `undefined`. */
const last = (ref, proofs) => proofs.filter((p) => ref in p.tests).at(-1)?.tests[ref].result

/** Réussite historique de tests cités : le dernier résultat de chacun, tous commits confondus. */
function historyText (refs, proofs) {
  if (refs.length === 0) return '—'
  const all = runs(proofs, () => true)
  const seen = refs.map((ref) => last(ref, all))
  const count = (result) => seen.filter((s) => s === result).length
  if (count('failed') > 0) return `Échoué (${count('failed')} sur ${refs.length})`
  if (count('passed') === refs.length) return `Réussi (${refs.length} sur ${refs.length})`
  return count('passed') === 0 ? 'Aucune fiche' : `Partiel (${count('passed')} sur ${refs.length})`
}

/** Pourquoi un test cité n'est pas prouvé sur le candidat, ou `null` s'il l'est. */
function unproven (ref, proofs, commit) {
  const current = runs(proofs, (p) => p.commit === commit)
  const found = current.filter((p) => ref in p.tests).at(-1)
  if (!found) return `${ref} : aucun résultat sur le candidat`
  const { result, step } = found.tests[ref]
  if (result !== 'passed') return `${ref} : ${{ failed: 'échoué', unstable: 'instable (échoué, puis réussi à la relance)' }[result] ?? 'résultat inconnu'} sur le candidat (${found.id})`
  const { status, origin } = found.steps[step]
  if (status !== 'passed') return `${ref} : repris du cache (${origin?.run ?? 'origine inconnue'}), pas exécuté sur le candidat (seve ci rerun ${found.id} --no-cache)`
  return null
}

const day = (instant) => new Intl.DateTimeFormat('fr-CA', { timeZone: 'Europe/Paris' }).format(new Date(instant))

/** Pourquoi un contrôle qui dépend d'un état extérieur ne vaut pas au jour du gel, ou `null`. */
function stale (step, proofs, commit, freeze) {
  const found = runs(proofs, (p) => p.commit === commit).flatMap((p) => p.steps.filter((s) => s.name === step).map((s) => ({ id: p.id, status: s.status, day: day(p.finished_at) })))
  if (found.length === 0) return `« ${step} » : aucun résultat sur le candidat`
  const played = found.filter((s) => s.status !== 'proven').at(-1)
  if (!played) return `« ${step} » : repris du cache (${found.at(-1).id}), alors que son résultat dépend du jour`
  if (played.status !== 'passed') return `« ${step} » : échoué sur le candidat (${played.id})`
  return played.day === freeze ? null : `« ${step} » : joué le ${played.day}, pas le jour du gel (${freeze})`
}

/** Pourquoi une recette exigée n'est pas prouvée sur le candidat, ou `null`. */
function unplayed (c, platform, proofs, manifest) {
  const recipes = proofs.filter((p) => p.type === 'recipe' && p.case === c.id && p.commit === manifest.candidate.source_commit && p.platform === platform)
  const known = new Set((manifest.candidate.artifacts ?? []).map((a) => a.sha256))
  const wanted = c.performed_by ?? null
  const by = recipes.filter((p) => wanted === null || p.performed_by === wanted)
  if (by.length === 0) return `aucune recette ${PLATFORMS[platform]} sur le candidat${wanted === 'third_party' ? ' par un tiers' : ''}`
  const recipe = by.sort((a, b) => a.date.localeCompare(b.date)).at(-1)
  if (recipe.verdict !== 'passed') return `recette ${PLATFORMS[platform]} ${recipe.verdict === 'failed' ? 'échouée' : 'bloquée'} (${recipe.id})`
  const foreign = recipe.artifacts.filter((a) => !known.has(a.sha256))
  return foreign.length > 0 ? `recette ${recipe.id} jouée sur un artefact absent du candidat (${foreign.map((a) => a.name).join(', ')})` : null
}

/** Tout ce qui manque à un cas pour être réussi sur le candidat. */
function gaps (c, proofs, manifest, freeze) {
  const commit = manifest.candidate.source_commit
  const found = c.tests.map((ref) => unproven(ref, proofs, commit))
  if (c.class === 'test_to_complete') found.push('classé « test à compléter » : le compléter, puis le reclasser')
  for (const platform of c.platforms ?? []) found.push(unplayed(c, platform, proofs, manifest))
  if (freeze) for (const step of c.external_steps ?? []) found.push(stale(step, proofs, commit, freeze))
  return found.filter(Boolean)
}

/**
 * Revue de gel : liste de ce qui empêche de geler le candidat, vide si rien. Une fonction revendiquée passe si
 * au moins un cas accepté et un cas refusé, et tous ses essais, ont réussi sur le candidat.
 */
export function freezeReview (root) {
  const errors = []
  const manifest = JSON.parse(read(root, MANIFEST))
  const registry = loadRegistry(root)
  const proofs = loadProofs(root, errors)
  const { candidate } = manifest
  if (candidate?.source_commit == null) {
    errors.push('aucun candidat inscrit : aucune preuve ne peut lui être rattachée (node tools/cspn/dossier.mjs --candidat)')
    return errors
  }
  const freeze = candidate.freeze_date ?? day(Date.now())
  if (!DAY.test(freeze)) errors.push(`date de gel ${JSON.stringify(freeze)} invalide : AAAA-MM-JJ attendu`)
  if ((candidate.artifacts ?? []).length === 0) errors.push('aucun artefact du candidat inscrit : une recette ne peut pas y être rattachée')
  const claimed = registry.functions.filter((f) => f.claimed)
  for (const f of claimed) {
    for (const [refs, what] of [[f.accept, 'cas accepté'], [f.refuse, 'cas refusé']]) {
      const why = refs.map((ref) => unproven(ref, proofs, candidate.source_commit)).filter(Boolean)
      if (refs.length === 0 || why.length > 0) errors.push(`${f.id} : fonction revendiquée sans preuve complète d'un ${what}${why.length > 0 ? ` : ${why.join(' ; ')}` : ''}`)
    }
  }
  for (const c of registry.cases) {
    if (c.class === 'cesti') continue
    if (c.out_of_scope) {
      if (!c.out_of_scope.confirmed) errors.push(`${c.id} : hors périmètre sans décision confirmée (${c.out_of_scope.decision})`)
      continue
    }
    const carried = c.functions.filter((id) => claimed.some((f) => f.id === id))
    const why = c.candidate.result === 'blocked' ? [`bloqué par ${c.blocked_by.map((n) => `#${n}`).join(', ')}`] : gaps(c, proofs, manifest, freeze)
    if (why.length === 0 && c.candidate.result !== 'passed') why.push(`inscrit « ${RESULTS[c.candidate.result]} » dans le registre`)
    if (why.length > 0) errors.push(`${c.id} (${carried.join(', ') || 'aucune fonction revendiquée'}) : ${why.join(' ; ')}`)
  }
  return errors
}

function checkCase (c, known, proofs, manifest, wrong) {
  if (!(c.class in CLASSES)) wrong(`classe ${JSON.stringify(c.class)} inconnue`)
  if (!Array.isArray(c.functions) || c.functions.length === 0) wrong('aucune fonction rattachée')
  for (const f of c.functions ?? []) if (!known.has(f)) wrong(`fonction ${f} inconnue`)
  for (const p of c.platforms ?? []) if (!(p in PLATFORMS)) wrong(`plateforme ${JSON.stringify(p)} inconnue`)
  if (c.performed_by !== undefined && !PERFORMERS.includes(c.performed_by)) wrong(`exécutant ${JSON.stringify(c.performed_by)} inconnu`)
  if (c.class === 'system_recipe' && (c.platforms ?? []).length === 0) wrong('recette système sans plateforme')
  if (c.class === 'existing_test' && c.tests.length === 0) wrong('classé « test existant » sans aucun test cité')
  if (c.class !== 'existing_test' && !c.missing) wrong('ce qui manque n\'est pas écrit')
  if (c.class === 'existing_test' && c.missing) wrong('classé « test existant » alors qu\'il manque quelque chose')
  const { result, evidence } = c.candidate ?? {}
  if (!(result in RESULTS)) wrong(`résultat ${JSON.stringify(result)} inconnu`)
  if ((result === 'blocked') !== (c.blocked_by.length > 0)) wrong('« bloqué » va avec le ticket en cause, et un ticket en cause avec « bloqué »')
  if (c.blocked_by.some((n) => !Number.isInteger(n))) wrong('ticket en cause invalide')
  const ids = new Set(proofs.map((p) => p.id))
  for (const id of [...(evidence ?? []), ...(c.independent?.evidence ?? [])]) if (!ids.has(id)) wrong(`fiche ${id} absente de preuves/`)
  if (['passed', 'failed'].includes(result)) {
    if (manifest.candidate?.source_commit == null) wrong(`« ${RESULTS[result]} » sur le candidat, mais aucun candidat n'est inscrit`)
    else {
      if (evidence.length === 0) wrong(`« ${RESULTS[result]} » sur le candidat sans fiche`)
      if (proofs.some((p) => evidence.includes(p.id) && p.commit !== manifest.candidate.source_commit)) wrong('fiche d\'un autre commit que le candidat')
      if (result === 'passed') for (const why of gaps(c, proofs, manifest, null)) wrong(`« Réussi » sur le candidat, mais ${why}`)
    }
  } else if (evidence?.length > 0) wrong(`« ${RESULTS[result]} » avec une fiche du candidat`)
  const judged = c.independent?.result
  if (!(judged in RESULTS)) wrong(`résultat indépendant ${JSON.stringify(judged)} inconnu`)
  else if (judged !== 'not_executed' && !proofs.some((p) => c.independent.evidence.includes(p.id) && p.performed_by === 'cesti' && p.case === c.id && p.verdict === judged)) wrong('résultat indépendant sans fiche concordante du CESTI')
}

/** Ajoute à `errors` les écarts du registre, des fiches et des tableaux. */
export function checkCoverage (root, manifest, errors) {
  let registry
  try { registry = loadRegistry(root) } catch (error) {
    errors.push(`${REGISTRY} : absent ou illisible (${error.message})`)
    return
  }
  const proofs = loadProofs(root, errors)
  const wrong = (what) => errors.push(`${REGISTRY} : ${what}`)

  const functions = registry.functions.map((f) => f.id)
  const target = [...read(root, TARGET).matchAll(/^### (FS-\d+) /gm)].map((m) => m[1])
  if (functions.join() !== target.join()) wrong(`fonctions (${functions.join(', ')}) différentes de celles de la cible (${target.join(', ')})`)
  for (const f of registry.functions) {
    if (f.claimed && (f.accept.length === 0 || f.refuse.length === 0)) wrong(`${f.id} : fonction revendiquée sans test d'un cas accepté et d'un cas refusé`)
    for (const ref of f.accept) if (f.refuse.includes(ref)) wrong(`${f.id} : ${ref} cité à la fois comme cas accepté et comme cas refusé`)
    if (!f.claimed && !f.reason) wrong(`${f.id} : fonction non revendiquée sans motif`)
    if (f.claimed && !registry.cases.some((c) => c.functions.includes(f.id) && c.class !== 'cesti' && !c.out_of_scope)) wrong(`${f.id} : fonction revendiquée sans essai`)
  }

  const plan = [...read(root, PLAN).matchAll(/^\|\s*(TEST-\d+)\s*\|/gm)].map((m) => m[1])
  const cases = registry.cases.map((c) => c.id)
  if (cases.join() !== plan.join()) {
    for (const id of plan) if (!cases.includes(id)) wrong(`${id} : dans le plan (08), absent du registre`)
    for (const id of cases) if (!plan.includes(id)) wrong(`${id} : dans le registre, absent du plan (08)`)
    if (new Set(cases).size !== cases.length) wrong('cas en double')
  }
  const known = new Set(functions)
  for (const c of registry.cases) checkCase(c, known, proofs, manifest, (what) => wrong(`${c.id} : ${what}`))
  for (const ref of citedRefs(registry)) {
    const why = missingTest(root, ref)
    if (why) wrong(why)
  }
  for (const c of registry.cases) for (const r of c.past_recipes ?? []) if (!existsSync(join(root, r.path))) wrong(`${c.id} : recette ${r.path} absente`)

  // Un correctif se prouve deux fois : son test échoue sur la révision affectée, puis réussit sur la corrigée.
  for (const r of registry.regressions ?? []) {
    for (const [id, result] of [[r.before, 'failed'], [r.after, 'passed']]) {
      const proof = proofs.find((p) => p.id === id)
      if (!proof) wrong(`${r.subject} : fiche ${id} absente de preuves/`)
      else for (const ref of r.tests) if (proof.tests[ref]?.result !== result) wrong(`${r.subject} : ${ref} n'est pas « ${RESULTS[result]} » dans ${id}`)
    }
  }

  for (const c of manifest.evaluation_tests?.cases ?? []) {
    const own = registry.cases.find((r) => r.id === c.id)
    if (own && (c.status !== MANIFEST_STATUS[own.candidate.result] || (c.evidence ?? []).join() !== own.candidate.evidence.join())) errors.push(`${MANIFEST} : ${c.id}, statut différent du registre (node tools/cspn/dossier.mjs --write)`)
  }
  const doc = existsSync(join(root, COVERAGE)) ? read(root, COVERAGE) : null
  if (doc === null) errors.push(`${COVERAGE} : document absent`)
  else if (withTables(doc, render(registry, proofs)) !== doc) errors.push(`${COVERAGE} : tableaux différents du registre et des fiches (node tools/cspn/dossier.mjs --write)`)

  // Une fois la date de gel posée, le dossier n'est cohérent que si la revue passe.
  if (manifest.candidate?.freeze_date != null) for (const e of freezeReview(root)) errors.push(`revue de gel : ${e}`)
}

const START = '<!-- couverture : début, écrit par node tools/cspn/dossier.mjs --write -->'
const END = '<!-- couverture : fin -->'

/** Le document avec ses tableaux remplacés, ajoutés à la fin sans repères, ou `null` si un repère manque ou se répète. */
function withTables (doc, tables) {
  const block = `${START}\n\n${tables}\n\n${END}`
  if (!doc.includes(START) && !doc.includes(END)) return `${doc}\n${block}\n`
  const [before, inside, ...more] = doc.split(START)
  const tail = inside?.split(END)
  return more.length > 0 || before.includes(END) || tail?.length !== 2 ? null : `${before}${block}${tail[1]}`
}

const cell = (text) => text.replaceAll('|', '\\|')
const issues = (numbers) => numbers.map((n) => `#${n}`).join(', ')

/**
 * Tableaux du document 20 : synthèse, cas, fonctions, tests cités, fiches. Ils ne disent pas quel candidat est
 * inscrit : l'inscription ne change que le manifeste (13).
 */
export function render (registry, proofs) {
  const count = (keep) => registry.cases.filter(keep).length
  const lines = []
  const table = (head, rows) => lines.push(`| ${head.join(' | ')} |`, `|${' --- |'.repeat(head.length)}`, ...rows.map((r) => `| ${r.map(cell).join(' | ')} |`), '')

  lines.push('### Synthèse', '')
  table(['Classe', 'Cas', 'Dont bloqués'], Object.entries(CLASSES).map(([k, label]) => [label, String(count((c) => c.class === k)), String(count((c) => c.class === k && c.candidate.result === 'blocked'))]))
  table(['Résultat sur le candidat', 'Cas'], Object.entries(RESULTS).map(([k, label]) => [label, String(count((c) => c.candidate.result === k))]))

  lines.push(`### Les ${registry.cases.length} cas`, '')
  table(['Cas', 'Fonctions', 'Classe', 'Tests présents', 'Réussite historique', 'Candidat', 'Jugement indépendant', 'Reste à produire'], registry.cases.map((c) => [
    c.id,
    c.functions.length > 6 ? 'Toutes' : c.functions.join(', '),
    `${CLASSES[c.class]}${c.platforms ? ` (${c.platforms.map((p) => PLATFORMS[p]).join(', ')})` : ''}`,
    c.tests.length > 0 ? String(c.tests.length) : 'Aucun',
    historyText(c.tests, proofs),
    c.candidate.result === 'blocked' ? `Bloqué par ${issues(c.blocked_by)}` : RESULTS[c.candidate.result],
    RESULTS[c.independent.result],
    [c.missing, c.out_of_scope && `Hors profil : ${c.out_of_scope.decision}${c.out_of_scope.confirmed ? '' : ', non confirmé'}.`, c.external_steps && `À rejouer le jour du gel : ${c.external_steps.join(' ; ')}.`].filter(Boolean).join(' ') || 'Exécution sur le candidat.',
  ]))

  lines.push('### Fonctions revendiquées', '')
  table(['Fonction', 'Revendiquée', 'Cas acceptés', 'Cas refusés', 'Réussite historique'], registry.functions.map((f) => [f.id, f.claimed ? 'Oui' : `Non. ${f.reason}`, String(f.accept.length), String(f.refuse.length), historyText([...f.accept, ...f.refuse], proofs)]))

  lines.push('### Tests cités', '', 'Un test de la console est prouvé par son fichier entier : le journal ne nomme pas chaque test.', '')
  const grouped = (refs) => {
    const files = new Map()
    for (const ref of refs) { const [file, name] = split(ref); files.set(file, [...(files.get(file) ?? []), name]) }
    return [...files].map(([file, names]) => `\`${file}\` : ${names.map((n) => (file.endsWith('.rs') ? `\`${n}\`` : `« ${n} »`)).join(', ')}`).join('<br>')
  }
  table(['Cas', 'Fichier : tests'], registry.cases.filter((c) => c.tests.length > 0).map((c) => [c.id, grouped(c.tests)]))
  table(['Fonction', 'Cas acceptés', 'Cas refusés'], registry.functions.filter((f) => f.claimed).map((f) => [f.id, grouped(f.accept), grouped(f.refuse)]))

  const past = registry.cases.flatMap((c) => (c.past_recipes ?? []).map((r) => [c.id, `[${posix.basename(r.path)}](${posix.relative(DOSSIER, r.path)})`, r.covered]))
  if (past.length > 0) {
    lines.push('### Recettes antérieures', '', 'Jouées avant ce registre, sans fiche : aucune ne vaut pour un candidat.', '')
    table(['Cas', 'Recette', 'Portée'], past)
  }

  if (proofs.length > 0) {
    lines.push('### Fiches', '')
    table(['Fiche', 'Nature', 'Commit', 'Fin ou date', 'Contenu'], [...proofs].sort((a, b) => a.id.localeCompare(b.id)).map((p) => {
      if (p.type === 'recipe') return [`[${p.id}](preuves/${p.id}.json)`, 'Recette', `\`${p.commit.slice(0, 8)}\``, p.date, `${p.case}, ${p.os} : ${RESULTS[p.verdict]}`]
      const all = Object.values(p.tests)
      const reused = all.filter((t) => p.steps[t.step].status === 'proven').length
      const failed = all.filter((t) => t.result === 'failed').length
      return [`[${p.id}](preuves/${p.id}.json)`, 'Run Sève', `\`${p.commit.slice(0, 8)}\``, p.finished_at, `${all.length} tests cités, dont ${reused} repris du cache${failed > 0 ? ` et ${failed} en échec` : ''}`]
    }))
  }
  if ((registry.regressions ?? []).length > 0) {
    lines.push('### Correctifs prouvés avant et après', '')
    table(['Correctif', 'Tests', 'Échec sur', 'Réussite sur'], registry.regressions.map((r) => [r.subject, grouped(r.tests), r.before, r.after]))
  }
  return lines.join('\n').trimEnd()
}

/** Réécrit les tableaux du document 20 et reporte les résultats du registre dans `manifest`. */
export function refreshCoverage (root, manifest) {
  const registry = loadRegistry(root)
  const file = join(root, COVERAGE)
  const doc = withTables(readFileSync(file, 'utf8'), render(registry, loadProofs(root, [])))
  if (doc === null) throw new PublishError(`${COVERAGE} : un repère des tableaux manque ou se répète, à remettre à la main`)
  writeFileSync(file, doc)
  for (const c of manifest.evaluation_tests?.cases ?? []) {
    const own = registry.cases.find((r) => r.id === c.id)
    if (own) Object.assign(c, { status: MANIFEST_STATUS[own.candidate.result], evidence: [...own.candidate.evidence] })
  }
}
