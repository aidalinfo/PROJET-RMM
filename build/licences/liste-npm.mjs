#!/usr/bin/env node
// Inventaire des paquets npm de PRODUCTION, sans le magasin pnpm (issue #257).
// `pnpm licenses list` relit l'index du magasin et échoue (ERR_PNPM_MISSING_PACKAGE_INDEX_FILE) quand un
// paquet n'y figure pas sous la clé attendue ; `pnpm list --prod --depth Infinity --json` ne lit que
// node_modules. Ce script convertit sa sortie au format de `pnpm licenses list --json`
// ({ "<licence>": [{ name, versions, paths, license, author, homepage, description }] }) que lit
// inventaire-npm.mjs.
// Usage : node liste-npm.mjs <pnpm-list.json> <sortie.json> [hors-image.txt]
// hors-image.txt : paquets de build absents de l'image (prouvé par verifier-hors-image.sh), exclus de l'inventaire.
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const [entree, sortie, horsImage] = process.argv.slice(2)
if (!entree || !sortie) {
  console.error('usage : liste-npm.mjs <pnpm-list.json> <sortie.json>')
  process.exit(2)
}

const exclus = new Set(horsImage
  ? readFileSync(horsImage, 'utf8').split('\n').filter((l) => l.trim() && !l.startsWith('#')).map((l) => l.split('|')[0].trim())
  : [])
const projets = JSON.parse(readFileSync(entree, 'utf8'))
const vus = new Map()
const optionnels = new Set()
const absents = []

function visiter(dependances, optionnel = false) {
  for (const [nom, noeud] of Object.entries(dependances ?? {})) {
    if (nom.startsWith('@rmm/') || !noeud?.path || exclus.has(nom)) continue
    if (optionnel) optionnels.add(noeud.path)
    if (!vus.has(noeud.path)) {
      vus.set(noeud.path, { nom, version: noeud.version })
      visiter(noeud.dependencies, optionnel)
      visiter(noeud.optionalDependencies, true)
    }
  }
}
for (const projet of projets) {
  visiter(projet.dependencies)
  visiter(projet.optionalDependencies, true)
}

function texteLicence(manifeste) {
  const l = manifeste.license ?? manifeste.licenses
  if (typeof l === 'string') return l
  if (Array.isArray(l)) return l.map((x) => (typeof x === 'string' ? x : x?.type)).filter(Boolean).join(' OR ')
  return l?.type ?? ''
}

const parLicence = {}
for (const [chemin, { nom, version }] of [...vus.entries()].sort((a, b) => a[1].nom.localeCompare(b[1].nom))) {
  let manifeste
  try {
    manifeste = JSON.parse(readFileSync(join(chemin, 'package.json'), 'utf8'))
  } catch (erreur) {
    // Paquet dont le dossier n'est pas installé (dépendance optionnelle d'une autre plateforme : esbuild,
    // rollup…) : absent de node_modules, donc absent de l'image. Un dossier présent mais illisible reste une erreur.
    if (erreur.code === 'ENOENT' && !existsSync(chemin)) { absents.push(`${nom}@${version}`); continue }
    console.error(`${nom}@${version} : package.json illisible (${chemin}) : ${erreur.message}`)
    process.exit(1)
  }
  const licence = texteLicence(manifeste) || 'Unknown'
  const auteur = typeof manifeste.author === 'string' ? manifeste.author : (manifeste.author?.name ?? '')
  const entreeLicence = {
    name: nom,
    versions: [version ?? manifeste.version],
    paths: [chemin],
    license: licence,
    author: auteur,
    homepage: manifeste.homepage ?? '',
    description: manifeste.description ?? '',
  }
  ;(parLicence[licence] ??= []).push(entreeLicence)
}
if (absents.length) console.log(`non installés (autres plateformes) : ${absents.length}`)
writeFileSync(sortie, JSON.stringify(parLicence, null, 2))
console.log(`liste npm : ${Object.values(parLicence).flat().length} paquets -> ${sortie}`)
