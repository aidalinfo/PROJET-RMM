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

// Exceptions de gitleaks : un bloc [[allowlists]] et sa `description`. Le contrôle est aussi structurel
// (issue #38) : la configuration ne peut qu'étendre les règles par défaut et ajouter des exceptions
// « fichier ET valeur ». Tout le reste est refusé, notamment ce qui rendrait l'analyse aveugle sans
// passer par une exception datée : tables [[rules…]] (règle redéfinie ou munie de sa propre exception),
// `disabledRules`, `path`/`url` de [extend] (configuration lue ailleurs), clés d'exception autres que
// `description`, `condition`, `paths`, `regexes` et `targetRules` (`stopwords`, `commits`, `regexTarget`…).
// Lecture ligne à ligne, en échec fermé : une ligne non reconnue est refusée.
const GITLEAKS_TOP_KEYS = ['title']
const GITLEAKS_EXTEND_KEYS = ['useDefault']
const GITLEAKS_ALLOWLIST_KEYS = ['description', 'condition', 'paths', 'regexes', 'targetRules']
const HEADER = /^\s*(\[\[?)\s*([^\]]*?)\s*(\]\]?)\s*(#.*)?$/
const KEY = /^\s*(?:"([^"]*)"|'([^']*)'|([A-Za-z0-9_.-]+))\s*=\s*(.*)$/

export function gitleaksExceptions(text, file = '') {
  const out = []
  const refuse = (line, msg) => out.push({ file, line, id: 'structure', due: null, crate: null, error: msg })
  let section = 'top'
  let current = null
  let useDefault = false
  const close = () => {
    if (!current) return
    const k = current.keys
    if (k.condition !== 'AND') refuse(current.line, '[[allowlists]] sans `condition = "AND"`')
    for (const name of ['paths', 'regexes']) {
      if (k[name] === undefined) refuse(current.line, `[[allowlists]] sans \`${name}\` : une exception vise un fichier ET une valeur`)
      else if (/^\[\s*\]/.test(k[name])) refuse(current.line, `[[allowlists]] : \`${name}\` vide`)
    }
    current = null
  }
  text.split('\n').forEach((line, i) => {
    const n = i + 1
    if (/^\s*(#.*)?$/.test(line)) return
    const header = HEADER.exec(line)
    if (header && !/^\s*\[\s*['"]/.test(line)) {
      close()
      const [, open, name, end] = header
      if (open === '[[' && end === ']]' && name === 'allowlists') {
        section = 'allowlist'
        current = { file, line: n, id: `allowlist ligne ${n}`, due: null, crate: null, keys: {} }
        out.push(current)
      } else if (open === '[' && end === ']' && name === 'extend') {
        section = 'extend'
      } else if (open === '[' && end === ']' && name === 'allowlist') {
        section = 'legacy'
        out.push({ file, line: 0, id: '[allowlist]', due: null, crate: null, legacy: true })
      } else {
        section = 'refused'
        refuse(n, `table ${open}${name}${end} interdite (seules [extend] et [[allowlists]] sont admises)`)
      }
      return
    }
    const key = KEY.exec(line)
    if (key) {
      const name = key[1] ?? key[2] ?? key[3]
      const value = key[4].trim()
      if (section === 'top' && !GITLEAKS_TOP_KEYS.includes(name)) refuse(n, `clé \`${name}\` interdite hors de [extend] et [[allowlists]]`)
      if (section === 'extend') {
        if (!GITLEAKS_EXTEND_KEYS.includes(name)) refuse(n, `[extend] : clé \`${name}\` interdite (seul \`useDefault = true\` est admis)`)
        else if (!/^true\s*(#.*)?$/.test(value)) refuse(n, '[extend] : `useDefault` doit valoir true')
        else useDefault = true
      }
      if (section === 'allowlist') {
        if (!GITLEAKS_ALLOWLIST_KEYS.includes(name)) refuse(n, `[[allowlists]] : clé \`${name}\` interdite`)
        current.keys[name] = /^["']([^"']*)["']\s*(#.*)?$/.exec(value)?.[1] ?? value
        // Tableau ouvert sur plusieurs lignes : vide tant qu'aucun élément ne suit.
        current.open = /^\[\s*(#.*)?$/.test(value) ? name : null
        if (current.open) current.keys[name] = '[]'
        if (name === 'description') current.due = DUE.exec(value)?.[1] ?? null
      }
      return
    }
    // Suite d'un tableau sur plusieurs lignes : élément entre guillemets ou crochet fermant.
    if (/^\s*(['"\]])/.test(line)) {
      if (current?.open && /^\s*['"]/.test(line)) current.keys[current.open] = 'éléments'
      if (current && /^\s*\]/.test(line)) current.open = null
      return
    }
    refuse(n, `ligne non reconnue : ${line.trim().slice(0, 40)}`)
  })
  close()
  if (!useDefault) refuse(0, '`[extend] useDefault = true` absent : les règles par défaut de gitleaks sont exigées')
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
    if (e.error) { errors.push(`${e.file}:${e.line} : ${e.error}`); continue }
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
  for (const e of all.filter((x) => !x.error)) console.log(`${e.file}:${e.line} ${e.id}${e.crate ? ` (crate ${e.crate})` : ''} : réexamen avant le ${e.due ?? '?'}`)
  if (errors.length) {
    for (const m of errors) console.error(m)
    process.exit(1)
  }
  console.log(`${all.length} exception(s) en règle au ${today}`)
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) main(process.argv.slice(2))
