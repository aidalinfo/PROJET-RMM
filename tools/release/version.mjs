#!/usr/bin/env node
// Version du produit : une seule commande pour la monter, et le garde-fou de la gate.
//
//   node tools/release/version.mjs 0.2.0     # monte la version partout (refuse non SemVer, ≤ actuelle)
//   node tools/release/version.mjs --check   # vérifie la cohérence sans rien écrire (job `version` de checks.yml)
//   node tools/release/version.mjs --root <dossier> …   # sur une autre racine (tests)
//
// SOURCE : le champ `version` de apps/console/package.json. C'est lui que lit `bumped()` dans
// .seve/workflows/main.yml (Sève ne lit que le champ `version` d'un fichier JSON) et qui donne le tag des
// images `v<version>`. Le package.json racine n'a volontairement PAS de version : l'y ajouter serait vu
// comme un bump par `bumped()`.
//
// Endroits réécrits (et vérifiés par --check), tous à la même version :
//   - apps/*/package.json et packages/*/package.json : champ `version` (paquets du workspace pnpm ;
//     pnpm-lock.yaml ne porte pas leur version, il n'a pas à être régénéré) ;
//   - Cargo.toml, `[workspace.package] version` : la version que rapportent rmm-server et l'agent
//     (CARGO_PKG_VERSION), celle des binaires, manifestes et paquets d'agents (build/agent-*) ;
//     chaque crates/*/Cargo.toml doit en hériter (`version.workspace = true`), --check le vérifie ;
//   - Cargo.lock, la version de chaque paquet du workspace (rmm-*, sans `source`) : la CI tourne en
//     `--locked`, un Cargo.lock en retard casserait cargo ;
//   - packages/api-client/openapi.json, `info.version` : utoipa y met CARGO_PKG_VERSION de rmm-server-api
//     et le test `openapi` compare le fichier engagé au contrat produit ;
//   - les pages engagées de la landing (apps/landing), régénérées par apps/landing/site/generer.mjs :
//     elles citent la version du serveur (tag Git, images). La version des AGENTS qu'elles proposent ne
//     suit pas : constante de apps/landing/site/telechargements.mjs, montée à la main.
// Non réécrits, volontairement : les `0.1.0` des tests (versions d'agents SIMULÉS, indépendantes du
// produit) et des comptes rendus de docs/recette/ (historiques).
//
// Procédure de release et effets d'une montée de version : docs/exploitation/release.md.
import { readFileSync, writeFileSync, readdirSync, existsSync } from 'node:fs'
import { join, relative } from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?$/
const COMMAND = 'node tools/release/version.mjs'

export class VersionError extends Error {}

/** Compare deux versions SemVer (ordre de priorité SemVer 2.0.0, § 11) : négatif, 0 ou positif. */
export function compareSemver (a, b) {
  const pa = a.match(SEMVER)
  const pb = b.match(SEMVER)
  if (!pa || !pb) throw new VersionError(`version non SemVer : ${!pa ? a : b}`)
  for (let i = 1; i <= 3; i++) {
    const d = Number(pa[i]) - Number(pb[i])
    if (d !== 0) return d
  }
  if (!pa[4] && !pb[4]) return 0
  if (!pa[4]) return 1
  if (!pb[4]) return -1
  const xa = pa[4].split('.')
  const xb = pb[4].split('.')
  for (let i = 0; i < Math.max(xa.length, xb.length); i++) {
    if (xa[i] === undefined) return -1
    if (xb[i] === undefined) return 1
    const na = /^\d+$/.test(xa[i])
    const nb = /^\d+$/.test(xb[i])
    if (na && nb) {
      const d = Number(xa[i]) - Number(xb[i])
      if (d !== 0) return d
    } else if (na !== nb) {
      return na ? -1 : 1
    } else if (xa[i] !== xb[i]) {
      return xa[i] < xb[i] ? -1 : 1
    }
  }
  return 0
}

// --- Lecture et réécriture de chaque endroit, sans toucher au reste du fichier ----------------------

const JSON_VERSION = /^(\s*"version"\s*:\s*")([^"]*)(")/m

function workspacePackages (root) {
  const files = []
  for (const dir of ['apps', 'packages']) {
    if (!existsSync(join(root, dir))) continue
    for (const name of readdirSync(join(root, dir)).sort()) {
      const file = join(root, dir, name, 'package.json')
      if (existsSync(file)) files.push(file)
    }
  }
  return files
}

/** Champ `version` de premier niveau d'un package.json (la première clé `version` du fichier). */
const packageJson = (file) => ({
  file,
  label: 'version',
  read: (text) => {
    const parsed = JSON.parse(text)
    return typeof parsed.version === 'string' ? parsed.version : null
  },
  write: (text, v) => text.replace(JSON_VERSION, (_, a, _old, c) => `${a}${v}${c}`),
})

const OPENAPI_INFO = /("info"\s*:\s*\{[\s\S]*?\n {4}"version"\s*:\s*")([^"]*)(")/
const openapi = (file) => ({
  file,
  label: 'info.version',
  read: (text) => JSON.parse(text).info?.version ?? null,
  write: (text, v) => text.replace(OPENAPI_INFO, (_, a, _old, c) => `${a}${v}${c}`),
})

const WORKSPACE_VERSION = /(^\[workspace\.package\][^[]*?^version = ")([^"]*)(")/m
const cargoToml = (file) => ({
  file,
  label: '[workspace.package] version',
  read: (text) => text.match(WORKSPACE_VERSION)?.[2] ?? null,
  write: (text, v) => text.replace(WORKSPACE_VERSION, (_, a, _old, c) => `${a}${v}${c}`),
})

/** Paquets du workspace dans Cargo.lock : blocs `[[package]]` nommés rmm-* et sans `source`. */
function lockBlocks (text) {
  return text.split(/(?=^\[\[package\]\]$)/m).map((block) => ({
    block,
    name: block.match(/^name = "([^"]*)"/m)?.[1],
    version: block.match(/^version = "([^"]*)"/m)?.[1],
    workspace: /^name = "rmm-/m.test(block) && !/^source = /m.test(block),
  }))
}

function cargoLock (file) {
  return {
    file,
    label: 'paquets rmm-* du workspace',
    read: (text) => {
      const ws = lockBlocks(text).filter((b) => b.workspace)
      if (ws.length === 0) return null
      const versions = [...new Set(ws.map((b) => b.version))]
      return versions.length === 1
        ? versions[0]
        : ws.map((b) => `${b.name}=${b.version}`).join(', ')
    },
    write: (text, v) => lockBlocks(text)
      .map((b) => (b.workspace ? b.block.replace(/^version = "[^"]*"/m, `version = "${v}"`) : b.block))
      .join(''),
  }
}

/** Tous les endroits, la source en premier. */
export function locations (root) {
  const source = join(root, 'apps/console/package.json')
  return [
    packageJson(source),
    ...workspacePackages(root).filter((f) => f !== source).map(packageJson),
    cargoToml(join(root, 'Cargo.toml')),
    cargoLock(join(root, 'Cargo.lock')),
    openapi(join(root, 'packages/api-client/openapi.json')),
  ]
}

const SITE_GENERATOR = 'apps/landing/site/generer.mjs'
const SITE_STALE_EXIT = 3

/**
 * Lance le générateur de la racine visée (processus à part : ses modules lisent la version de CETTE racine).
 * Rend les fichiers en retard avec `--check`, rien sans.
 */
function site (root, ...args) {
  if (!existsSync(join(root, SITE_GENERATOR))) return []
  const res = spawnSync(process.execPath, [join(root, SITE_GENERATOR), ...args], { encoding: 'utf8' })
  if (res.status === 0) return []
  if (res.status === SITE_STALE_EXIT) return res.stdout.split('\n').filter(Boolean)
  throw new VersionError(`${SITE_GENERATOR} en échec :\n${res.stderr || res.error?.message}`)
}

/** Crates qui n'héritent pas de la version du workspace (elles échapperaient à la montée). */
function cratesWithOwnVersion (root) {
  const dir = join(root, 'crates')
  if (!existsSync(dir)) return []
  return readdirSync(dir).sort()
    .map((name) => join(dir, name, 'Cargo.toml'))
    .filter((file) => existsSync(file))
    .filter((file) => !/^version\.workspace\s*=\s*true/m.test(readFileSync(file, 'utf8')))
}

/** Vérifie que tout porte la version de la source. Rend { version, errors }. */
export function check (root) {
  const all = locations(root)
  const errors = []
  const source = all[0]
  if (!existsSync(source.file)) throw new VersionError(`${relative(root, source.file)} introuvable`)
  const version = source.read(readFileSync(source.file, 'utf8'))
  if (!version) throw new VersionError(`champ version absent de ${relative(root, source.file)}`)
  if (!SEMVER.test(version)) errors.push(`${relative(root, source.file)} : version non SemVer « ${version} »`)
  for (const loc of all.slice(1)) {
    const rel = relative(root, loc.file)
    if (!existsSync(loc.file)) { errors.push(`${rel} introuvable`); continue }
    const found = loc.read(readFileSync(loc.file, 'utf8'))
    if (found === null) errors.push(`${rel} : ${loc.label} introuvable`)
    else if (found !== version) errors.push(`${rel} : ${loc.label} = ${found}, attendu ${version}`)
  }
  for (const file of cratesWithOwnVersion(root)) {
    errors.push(`${relative(root, file)} : version propre, attendu \`version.workspace = true\``)
  }
  const stale = site(root, '--check')
  if (stale.length > 0) {
    errors.push(`apps/landing : pages en retard (${stale.join(', ')}), à régénérer par \`node ${SITE_GENERATOR}\``)
  }
  return { version, errors }
}

/** Monte la version partout. Rend la liste des fichiers modifiés. */
export function bump (root, next) {
  if (!SEMVER.test(next)) throw new VersionError(`version non SemVer : « ${next} » (attendu X.Y.Z ou X.Y.Z-pré)`)
  const { version: current, errors } = check(root)
  if (errors.length > 0) {
    throw new VersionError(`dépôt déjà incohérent, à corriger d'abord :\n  ${errors.join('\n  ')}`)
  }
  if (compareSemver(next, current) <= 0) {
    throw new VersionError(`${next} n'est pas supérieure à la version actuelle ${current}`)
  }
  const changed = []
  for (const loc of locations(root)) {
    const before = readFileSync(loc.file, 'utf8')
    const after = loc.write(before, next)
    if (loc.read(after) !== next) throw new VersionError(`${relative(root, loc.file)} : réécriture impossible`)
    writeFileSync(loc.file, after)
    changed.push(relative(root, loc.file))
  }
  const pages = site(root, '--check')
  site(root)
  changed.push(...pages.map((file) => `apps/landing/${file}`))
  const after = check(root)
  if (after.errors.length > 0) throw new VersionError(`incohérent après réécriture :\n  ${after.errors.join('\n  ')}`)
  return { from: current, to: next, changed }
}

function main (argv) {
  let root = fileURLToPath(new URL('../..', import.meta.url))
  const args = [...argv]
  const r = args.indexOf('--root')
  if (r !== -1) {
    root = args[r + 1]
    args.splice(r, 2)
  }
  if (args.length !== 1 || args[0] === '-h' || args[0] === '--help') {
    console.error(`usage : ${COMMAND} <x.y.z> | --check`)
    return 2
  }
  try {
    if (args[0] === '--check') {
      const { version, errors } = check(root)
      if (errors.length > 0) {
        console.error(`version : incohérente (source apps/console/package.json = ${version}) :`)
        for (const e of errors) console.error(`  ${e}`)
        console.error(`Pour réaligner, lancer \`${COMMAND} <nouvelle version>\` (docs/exploitation/release.md).`)
        return 1
      }
      console.log(`version ${version} : cohérente`)
      return 0
    }
    const { from, to, changed } = bump(root, args[0])
    console.log(`version ${from} -> ${to}, fichiers modifiés :`)
    for (const f of changed) console.log(`  ${f}`)
    console.log('Suite : seve test, puis seve land (docs/exploitation/release.md).')
    return 0
  } catch (e) {
    if (e instanceof VersionError) {
      console.error(`version : ${e.message}`)
      return 1
    }
    throw e
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  process.exitCode = main(process.argv.slice(2))
}
