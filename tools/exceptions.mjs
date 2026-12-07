// Échéances des exceptions de sécurité versionnées (issues #38 et #41) :
//   - .cargo/audit.toml et pnpm-workspace.yaml : avis ignorés par l'audit des dépendances ;
//   - .gitleaks.toml : valeurs factices admises par l'analyse de secrets.
// Chaque exception porte « réexamen avant le AAAA-MM-JJ ». Le contrôle échoue si la date manque, est
// passée, ou tombe à plus de MAX_DAYS jours : une exception est toujours bornée dans le temps.
// Les avis Rust nomment en plus le crate en cause (« crate <nom> ») : la garde du graphe résolu
// (tools/audit-dependances.sh graphe) vérifie qu'il n'est pas compilé.
//
//   node tools/exceptions.mjs audit .cargo/audit.toml pnpm-workspace.yaml
//   node tools/exceptions.mjs gitleaks .gitleaks.toml
//   node tools/exceptions.mjs crates .cargo/audit.toml     # crates des avis Rust, un par ligne
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

export const MAX_DAYS = 366
const ADVISORY = /\b(RUSTSEC-\d{4}-\d{4}|GHSA(?:-[0-9a-z]{4}){3})\b/
const DUE = /réexamen avant le (\d{4}-\d{2}-\d{2})/
const CRATE = /\bcrate ([A-Za-z0-9_-]+)/

// Avis ignorés : une ligne dont la partie code (avant `#`) nomme un avis. Sa justification courte, sa
// date de réexamen et, pour RustSec, son crate sont sur la même ligne, en commentaire.
export function auditExceptions(text, file = '') {
  const out = []
  text.split('\n').forEach((line, i) => {
    const hash = line.indexOf('#')
    const code = hash < 0 ? line : line.slice(0, hash)
    const comment = hash < 0 ? '' : line.slice(hash + 1)
    const id = ADVISORY.exec(code)?.[1]
    if (!id) return
    out.push({ file, line: i + 1, id, due: DUE.exec(comment)?.[1] ?? null, crate: CRATE.exec(comment)?.[1] ?? null })
  })
  return out
}

// Exceptions de gitleaks : un bloc [[allowlists]] et sa `description`.
export function gitleaksExceptions(text, file = '') {
  const out = []
  let current = null
  text.split('\n').forEach((line, i) => {
    if (/^\s*\[\[allowlists\]\]\s*$/.test(line)) {
      current = { file, line: i + 1, id: `allowlist ligne ${i + 1}`, due: null, crate: null }
      out.push(current)
    } else if (/^\s*\[/.test(line)) {
      current = null
    } else if (current && /^\s*description\s*=/.test(line)) {
      current.due = DUE.exec(line)?.[1] ?? null
    }
  })
  // Ancienne syntaxe à table unique : refusée, elle échapperait au contrôle.
  if (/^\s*\[allowlist\]\s*$/m.test(text)) out.push({ file, line: 0, id: '[allowlist]', due: null, crate: null, legacy: true })
  return out
}

function isDate(s) {
  const d = new Date(`${s}T00:00:00Z`)
  return !Number.isNaN(d.getTime()) && d.toISOString().slice(0, 10) === s
}

// Messages d'erreur ; vide si tout est en règle. `today` : AAAA-MM-JJ.
export function check(exceptions, today, { requireCrate = false } = {}) {
  const errors = []
  const limit = new Date(`${today}T00:00:00Z`)
  limit.setUTCDate(limit.getUTCDate() + MAX_DAYS)
  for (const e of exceptions) {
    const where = `${e.file}:${e.line} (${e.id})`
    if (e.legacy) { errors.push(`${e.file} : table [allowlist] unique interdite, utiliser [[allowlists]] avec une date de réexamen`); continue }
    if (!e.due) errors.push(`${where} : « réexamen avant le AAAA-MM-JJ » absent`)
    else if (!isDate(e.due)) errors.push(`${where} : date de réexamen invalide (${e.due})`)
    else if (e.due < today) errors.push(`${where} : échéance dépassée (réexamen avant le ${e.due}) ; réexaminer l'exception`)
    else if (new Date(`${e.due}T00:00:00Z`) > limit) errors.push(`${where} : échéance au-delà de ${MAX_DAYS} jours (${e.due})`)
    if (requireCrate && e.id.startsWith('RUSTSEC-') && !e.crate) errors.push(`${where} : « crate <nom> » absent`)
  }
  return errors
}

function main([mode, ...files]) {
  const today = process.env.EXCEPTIONS_TODAY ?? new Date().toISOString().slice(0, 10)
  const parse = mode === 'gitleaks' ? gitleaksExceptions : auditExceptions
  if (!['audit', 'gitleaks', 'crates'].includes(mode) || files.length === 0) {
    console.error('usage : node tools/exceptions.mjs audit|gitleaks|crates <fichier>…')
    process.exit(2)
  }
  const all = files.flatMap((f) => parse(readFileSync(f, 'utf8'), f))
  if (mode === 'crates') {
    for (const c of new Set(all.filter((e) => e.crate).map((e) => e.crate))) console.log(c)
    return
  }
  const errors = check(all, today, { requireCrate: mode === 'audit' })
  for (const e of all) console.log(`${e.file}:${e.line} ${e.id}${e.crate ? ` (crate ${e.crate})` : ''} : réexamen avant le ${e.due ?? '?'}`)
  if (errors.length) {
    for (const m of errors) console.error(m)
    process.exit(1)
  }
  console.log(`${all.length} exception(s) en règle au ${today}`)
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) main(process.argv.slice(2))
