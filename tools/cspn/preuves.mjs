// Fiche de preuve d'un run Sève pour le dossier CSPN (issue #78, docs/certification/cspn/20-preuves-et-couverture.md).
//
//   node tools/cspn/preuves.mjs collecter <run> --originaux <dossier hors du dépôt> [--test <fichier::nom>]...
//   node tools/cspn/preuves.mjs verifier --originaux <dossier>
//
// `collecter` lit le run par la CLI `seve`, garde les journaux COMPLETS dans le dossier des originaux et
// n'écrit dans le dépôt qu'une fiche courte (docs/certification/cspn/preuves/<run>.json) : identifiants, commit,
// commandes, empreintes des journaux, et le résultat des seuls tests cités par le registre de couverture. Une
// étape reprise du cache y porte le run et le commit où elle a vraiment tourné. Ni nom de machine, ni compte.
// `--test` limite la fiche aux tests nommés : preuve d'un correctif, échec avant puis réussite après.
//
// `verifier` recalcule l'empreinte des originaux et la compare à celle des fiches.
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

import { PublishError } from '../release/errors.mjs'
import { citedRefs, externalSteps, loadProofs, loadRegistry, PROOFS } from './couverture.mjs'

const RUN = /^r_[a-z0-9]{8,}$/
const WORKFLOWS = '.seve/workflows/checks.yml'
const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex')
// eslint-disable-next-line no-control-regex
const plain = (text) => text.replace(/\u001b\[[0-9;]*m/g, '')

/** Sections d'un journal par étape : `seve : étape « Nom »`, dans l'ordre. */
export function sections (stdout) {
  const marks = [...stdout.matchAll(/^seve : étape « (.*) »$/gm)]
  return marks.map((m, i) => ({ step: m[1], start: m.index, end: marks[i + 1]?.index ?? stdout.length }))
}

/**
 * Résultats des tests Rust d'un journal. Cargo écrit « Running … » sur la sortie d'erreur et les tests sur la
 * sortie standard, que Sève garde séparées : les deux listes se suivent dans le même ordre. Un nombre différent
 * est refusé, jamais deviné.
 */
export function rustResults (stdout, stderr) {
  const binaries = [...stderr.matchAll(/^\s*(?:Running (unittests )?(\S+) \(\S*\/deps\/([a-z0-9_]+)-[0-9a-f]+\)|Doc-tests (\S+))$/gm)]
  const blocks = [...stdout.matchAll(/^running \d+ tests?$/gm)]
  if (binaries.length !== blocks.length) throw new PublishError(`journal Rust illisible : ${binaries.length} binaires annoncés, ${blocks.length} séries de tests`)
  const results = []
  let crate = null
  for (const [i, [, unit, source, binary]] of binaries.entries()) {
    if (!source) continue
    if (unit) crate = `crates/${binary.replace(/^rmm_/, '').replaceAll('_', '-')}`
    const { index } = blocks[i]
    const text = stdout.slice(index, blocks[i + 1]?.index ?? stdout.length)
    const failures = /^test result: \w+\. \d+ passed; (\d+) failed;/m.exec(text)?.[1]
    const found = [...text.matchAll(/^test (\S+)(?: - should panic)? \.\.\. ?(.*)$/gm)]
    for (const [n, [, name, tail]] of found.entries()) {
      // `--nocapture` : ce qu'un test affiche s'intercale, et « ok » vient seul sur une ligne suivante.
      const body = `${tail}\n${text.slice(found[n].index + found[n][0].length, found[n + 1]?.index ?? text.length)}`
      let result = /^(ok|FAILED|ignored)\b/m.exec(body)?.[1]
      if (!result && failures === '0') result = 'ok'
      results.push({ index, crate, source: unit ? null : `${crate}/${source}`, name, result: { ok: 'passed', FAILED: 'failed', ignored: 'ignored' }[result] ?? 'unknown' })
    }
  }
  return results
}

/** Module d'un fichier source dans son crate : `src/files/tests.rs` → `files::tests`, `src/lib.rs` → ``. */
const modulePath = (file) => file.replace(/^.*?\/src\//, '').replace(/\.rs$/, '').replace(/(^|\/)(lib|main|mod)$/, '').split('/').filter(Boolean).join('::')

/** Résultat d'un test joué une ou plusieurs fois : Sève relance une fois une étape rouge. */
const settle = (results) => (results.at(-1) === 'passed' && results.includes('failed') ? 'unstable' : results.at(-1))

/** Résultat d'un test cité dans la section d'une étape, ou `null` s'il n'y est pas. */
export function resultIn (ref, { text, rust, command }) {
  const [file, name] = [ref.slice(0, ref.indexOf('::')), ref.slice(ref.indexOf('::') + 2)]
  if (file.endsWith('.rs')) {
    const crate = file.split('/').slice(0, 2).join('/')
    const prefix = modulePath(file)
    const found = rust.filter((r) => file.includes('/src/')
      ? r.source === null && r.crate === crate && r.name.split('::').at(-1) === name && (prefix === '' || r.name.startsWith(`${prefix}::`))
      : r.source === file && r.name.split('::').at(-1) === name)
    // Ignoré ici, joué dans le job à base : ce n'est pas un résultat.
    const played = found.filter((r) => r.result !== 'ignored')
    if (played.length === 0) return null
    if (new Set(played.map((r) => r.name)).size > 1) throw new PublishError(`${ref} : plusieurs tests de ce nom dans le journal`)
    return { result: settle(played.map((r) => r.result)) }
  }
  if (file.endsWith('.spec.ts')) {
    // Vitest n'écrit qu'une ligne par fichier : tout le fichier réussi, sans aucun test sauté, ou rien.
    const path = file.replace(/^apps\/console\//, '').replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
    const lines = [...text.matchAll(new RegExp(`^ *([✓❯×]) (?:\\|\\S+\\| )?${path} \\(\\d+ tests?([^)]*)\\)`, 'gm'))]
    if (lines.length === 0) return null
    return { result: settle(lines.map(([, mark, rest]) => (mark !== '✓' ? 'failed' : rest === '' ? 'passed' : 'unknown'))), scope: 'file' }
  }
  if (file.endsWith('.mjs')) {
    if (!command?.includes(file)) return null
    const lines = text.split('\n').filter((l) => /^[✔✖] /.test(l) && l.slice(2).replace(/ \([\d.]+ms\)$/, '') === name)
    return lines.length > 0 ? { result: settle(lines.map((l) => (l.startsWith('✔') ? 'passed' : 'failed'))) } : null
  }
  if (!command?.includes(dirname(file))) return null
  return text.split('\n').some((l) => l.replace(/^ok \d+ - /, '') === name && l !== name) ? { result: 'passed' } : null
}

/** Commandes `run:` d'une ligne, par nom d'étape. Un bloc `run: |` est noté comme tel. */
export function commands (yaml) {
  const found = {}
  for (const [, name, body] of yaml.matchAll(/^ {6}- name: (.*)\n((?: {8}.*\n| *\n)*)/gm)) {
    const run = /^ {8}run: (.*)$/m.exec(body)?.[1]
    if (run) found[name.replace(/^(['"])(.*)\1$/, '$2')] = run === '|' ? 'bloc de commandes (voir le workflow à ce commit)' : run
  }
  return found
}

/** Compose la fiche d'un run. `seve` rend `{ stdout, stderr }` d'une commande, `show` un fichier à un commit. */
export function compose (id, registry, { seve, show }, only = []) {
  if (!RUN.test(id)) throw new PublishError(`identifiant de run invalide : ${JSON.stringify(id)}`)
  const view = (run) => JSON.parse(seve(['ci', 'view', run, '--json']).stdout)
  const run = view(id)
  if (!run.finishedAt) throw new PublishError(`run ${id} pas encore terminé`)
  const origins = new Map()
  for (const [, job, from] of seve(['ci', 'view', id]).stdout.matchAll(/prouvée par (j_\w+) \(run (r_\w+)/g)) origins.set(job, from)
  const runs = new Map()
  const origin = (job) => {
    const from = origins.get(job)
    if (!from) throw new PublishError(`run d'origine du job ${job} introuvable`)
    if (!runs.has(from)) runs.set(from, view(from))
    return { job, run: from, commit: runs.get(from).sha, finished_at: runs.get(from).finishedAt }
  }
  // La gate d'une intégration lit ses workflows dans la branche cible, avant l'intégration.
  const workflow = show(run.event === 'land' ? run.jobs[0].baseSha : run.sha, WORKFLOWS)
  const byStep = commands(workflow.text)
  const logs = new Map()
  const log = (job) => {
    if (!logs.has(job)) {
      const { stdout, stderr } = seve(['logs', job])
      logs.set(job, { stdout, stderr, text: plain(stdout), rust: rustResults(stdout, stderr) })
    }
    return logs.get(job)
  }

  const known = citedRefs(registry)
  for (const ref of only) if (!known.includes(ref)) throw new PublishError(`${ref} : test non cité par le registre`)
  const refs = only.length > 0 ? only : known
  const external = only.length > 0 ? [] : externalSteps(registry)
  const steps = []
  const tests = {}
  for (const job of run.jobs) {
    for (const unit of job.units ?? []) {
      if (!['passed', 'failed', 'proven'].includes(unit.status)) continue
      const file = /file:(\S+)$/.exec(unit.key)?.[1]
      const name = file ? unit.name.slice(0, -` · ${file}`.length) : unit.name
      const command = byStep[name] ?? null
      const source = unit.provenBy ?? job.id
      const { text, stdout, rust } = log(source)
      const at = sections(stdout).filter((s) => s.step === name)
      const inside = rust.filter((r) => at.some((s) => r.index >= s.start && r.index < s.end))
      const own = { command, rust: inside, text: sections(text).filter((s) => s.step === name).map((s) => text.slice(s.start, s.end)).join('') }
      const cited = {}
      for (const ref of refs) {
        if (file && !ref.startsWith(`${file}::`)) continue
        const outcome = resultIn(ref, own)
        if (outcome) cited[ref] = outcome
      }
      if (Object.keys(cited).length === 0 && !external.includes(unit.name)) continue
      for (const [ref, outcome] of Object.entries(cited)) {
        if (ref in tests) throw new PublishError(`${ref} : résultat trouvé dans deux étapes du run`)
        tests[ref] = { ...outcome, step: steps.length }
      }
      steps.push({ name: unit.name, job: job.ciJob ?? null, command, status: unit.status, fingerprint: unit.fingerprint ?? null, log: source, origin: unit.provenBy ? origin(unit.provenBy) : null })
    }
  }
  const used = new Set(steps.map((s) => s.log))
  return {
    logs,
    proof: {
      schema_version: 1,
      type: 'seve_run',
      id,
      workflow: run.workflowPath,
      event: run.event,
      attempt: run.attempt,
      commit: run.sha,
      status: run.status,
      started_at: run.startedAt,
      finished_at: run.finishedAt,
      platform: [...new Set(run.jobs.flatMap((j) => j.runsOn ?? []))].sort(),
      commands_from: { path: WORKFLOWS, commit: workflow.commit, sha256: sha256(workflow.text) },
      logs: Object.fromEntries([...logs].filter(([job]) => used.has(job)).sort(([a], [b]) => a.localeCompare(b)).map(([job, { stdout, stderr }]) => [job, {
        stdout: { sha256: sha256(stdout), bytes: Buffer.byteLength(stdout) },
        stderr: { sha256: sha256(stderr), bytes: Buffer.byteLength(stderr) },
      }])),
      steps,
      tests: Object.fromEntries(Object.entries(tests).sort(([a], [b]) => a.localeCompare(b))),
    },
  }
}

/** Dossier des originaux : jamais dans le dépôt, qui est public. */
function originals (root, path) {
  const dir = resolve(path)
  const inside = relative(root, dir)
  if (inside === '' || !(inside === '..' || inside.startsWith(`..${sep}`))) throw new PublishError(`${dir} est dans le dépôt : les journaux complets se gardent ailleurs`)
  return dir
}

function collect (root, id, path, only) {
  const dir = originals(root, path)
  const call = (command, args) => {
    const r = spawnSync(command, args, { cwd: root, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
    if (r.error || r.status !== 0) throw new PublishError(`${command} ${args.join(' ')} : ${r.error?.message ?? r.stderr.trim()}`)
    return r
  }
  const { proof, logs } = compose(id, loadRegistry(root), {
    seve: (args) => call('seve', args),
    // Le commit d'un snapshot n'est pas dans le clone : le fichier de travail est alors pris, et la fiche le dit.
    show: (commit, file) => {
      const r = spawnSync('git', ['-C', root, 'show', `${commit}:${file}`], { encoding: 'utf8' })
      return r.status === 0 ? { text: r.stdout, commit } : { text: readFileSync(join(root, file), 'utf8'), commit: null }
    },
  }, only)
  mkdirSync(dir, { recursive: true })
  for (const [job, { stdout, stderr }] of logs) {
    if (!(job in proof.logs)) continue
    writeFileSync(join(dir, `${job}.stdout.log`), stdout)
    writeFileSync(join(dir, `${job}.stderr.log`), stderr)
  }
  const file = join(root, PROOFS, `${id}.json`)
  mkdirSync(dirname(file), { recursive: true })
  writeFileSync(file, `${JSON.stringify(proof, null, 2)}\n`)
  const counts = Object.values(proof.tests).reduce((n, { result }) => ({ ...n, [result]: (n[result] ?? 0) + 1 }), {})
  console.log(`${relative(root, file)} : commit ${proof.commit}, ${Object.keys(proof.tests).length} tests cités (${Object.entries(counts).map(([k, v]) => `${k} ${v}`).join(', ')}), ${Object.keys(proof.logs).length} journaux gardés dans ${dir}`)
  console.log('Reste à faire : node tools/cspn/dossier.mjs --write')
}

/** Écarts entre les originaux et les empreintes des fiches. Un original absent est un écart. */
export function verifyOriginals (root, path) {
  const dir = originals(root, path)
  const errors = []
  for (const proof of loadProofs(root, errors).filter((p) => p.type === 'seve_run')) {
    for (const [job, streams] of Object.entries(proof.logs)) {
      for (const [stream, expected] of Object.entries(streams)) {
        const file = join(dir, `${job}.${stream}.log`)
        if (!existsSync(file)) errors.push(`${proof.id} : ${basename(file)} absent`)
        else if (sha256(readFileSync(file)) !== expected.sha256) errors.push(`${proof.id} : ${basename(file)} différent de la fiche`)
      }
    }
  }
  return errors
}

function main (root, args) {
  const take = (option) => { const at = args.indexOf(option); return at < 0 ? undefined : args.splice(at, 2)[1] }
  const path = take('--originaux')
  const only = []
  for (let ref = take('--test'); ref !== undefined; ref = take('--test')) only.push(ref)
  if (path && args[0] === 'collecter' && args.length === 2) {
    collect(root, args[1], path, only)
    return 0
  }
  if (path && args[0] === 'verifier' && args.length === 1 && only.length === 0) {
    const errors = verifyOriginals(root, path)
    for (const e of errors) console.error(`✗ ${e}`)
    if (errors.length === 0) console.log('originaux conformes aux fiches')
    return errors.length > 0 ? 1 : 0
  }
  console.error(`usage : node tools/cspn/preuves.mjs collecter <run> --originaux <dossier hors du dépôt> [--test <fichier::nom>]...
        node tools/cspn/preuves.mjs verifier --originaux <dossier>`)
  return 2
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    process.exitCode = main(fileURLToPath(new URL('../..', import.meta.url)).replace(/\/$/, ''), process.argv.slice(2))
  } catch (error) {
    if (!(error instanceof PublishError)) throw error
    console.error(`✗ ${error.message}`)
    process.exitCode = 1
  }
}
