#!/usr/bin/env node
// Contrôle des fichiers d'agents extraits de l'image de construction (issue #75), dans les workflows
// .seve/workflows/agent-*.yml, juste après l'extraction et avant tout artefact et toute release.
//
// La signature est vérifiée par cryptographie DANS l'image (finalize.sh, package.sh : osslsigncode,
// rcodesign, apksigner), puis manifest.json est écrit avec la taille et le SHA-256 de chaque fichier. Les
// contrôles suivants du workflow lisent ce manifeste, pas les binaires. Ce script fait le lien : les fichiers
// qui vont être publiés sont, octet pour octet, ceux qui ont été vérifiés. Il ne refait PAS la vérification
// cryptographique (les runners n'ont pas ces outils) : pour la refaire, `paquet-livraison.mjs signatures`.
//
//   node tools/release/verifier-dist.mjs <dist> --commit <sha de 40 caractères>
//
// Refuse : fichier du manifeste absent, altéré ou de taille différente ; binaire ou paquet absent du manifeste
// (les motifs `files:` des releases le publieraient) ; lien symbolique ; autre commit ; autre version que celle
// du dépôt (apps/console/package.json). Un autre fichier hors manifeste (`.apk.idsig` posé par apksigner, texte
// de licence) est seulement signalé : aucune release ne le publie.
import { createHash } from 'node:crypto'
import { lstatSync, readFileSync, readdirSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const COMMIT = /^[0-9a-f]{40}$/

/** Chemin relatif sans `..`, sans racine ni antislash. */
export const safePath = (path) => typeof path === 'string' && path !== '' && !path.startsWith('/') && !path.includes('\\') &&
  path.split('/').every((part) => part !== '' && part !== '.' && part !== '..')

/** Fichier qu'une release d'agent publierait : binaire, paquet, archive. */
const PUBLISHABLE = /(^|\/)rmm-agent$|\.(exe|msi|deb|rpm|tar\.gz|pkg|dmg|apk|aab)$/i

export const sha256Of = (path) => createHash('sha256').update(readFileSync(path)).digest('hex')

/** Tous les chemins sous `dir`, relatifs et triés : `{ path, regular }`. Un lien n'est jamais suivi. */
export function walk (dir, prefix = '') {
  return readdirSync(join(dir, prefix), { withFileTypes: true }).flatMap((e) => {
    const path = prefix ? `${prefix}/${e.name}` : e.name
    return e.isDirectory() ? walk(dir, path) : [{ path, regular: e.isFile() }]
  }).sort((a, b) => (a.path < b.path ? -1 : 1))
}

/** `errors` : écarts entre `dir` et son manifest.json ; `unlisted` : fichiers hors manifeste sans conséquence. */
export function checkDist (dir, { version, commit }) {
  const errors = []
  const unlisted = []
  let manifest
  try {
    manifest = JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8'))
  } catch (error) {
    return { errors: [`manifest.json illisible : ${error.message}`], unlisted }
  }
  if (manifest.version !== version) errors.push(`manifest.json : version ${manifest.version}, ${version} attendue`)
  if (manifest.commit !== commit) errors.push(`manifest.json : commit ${manifest.commit}, ${commit} attendu`)
  const entries = Array.isArray(manifest.files) ? manifest.files : []
  if (!entries.length) errors.push('manifest.json : aucun fichier')
  const listed = new Set(['manifest.json'])
  for (const entry of entries) {
    if (!safePath(entry.path)) { errors.push(`manifest.json : chemin suspect ${JSON.stringify(entry.path)}`); continue }
    if (listed.has(entry.path)) errors.push(`${entry.path} : listé deux fois`)
    listed.add(entry.path)
    const stat = lstatSync(join(dir, entry.path), { throwIfNoEntry: false })
    if (!stat) { errors.push(`${entry.path} : absent`); continue }
    if (!stat.isFile()) { errors.push(`${entry.path} : lien ou fichier spécial`); continue }
    if (stat.size !== entry.size) errors.push(`${entry.path} : ${stat.size} octets, le manifeste annonce ${entry.size}`)
    const actual = sha256Of(join(dir, entry.path))
    if (actual !== entry.sha256) errors.push(`${entry.path} : SHA-256 ${actual}, le manifeste annonce ${entry.sha256}`)
  }
  for (const { path, regular } of walk(dir)) {
    if (listed.has(path)) continue
    if (!regular || PUBLISHABLE.test(path)) errors.push(`${path} : absent du manifeste`)
    else unlisted.push(path)
  }
  return { errors, unlisted }
}

function main ([dir, flag, commit, ...rest]) {
  if (!dir || flag !== '--commit' || !COMMIT.test(commit ?? '') || rest.length) {
    console.error('usage : verifier-dist.mjs <dist> --commit <sha de 40 caractères>')
    return 2
  }
  const { version } = JSON.parse(readFileSync(new URL('../../apps/console/package.json', import.meta.url), 'utf8'))
  const { errors, unlisted } = checkDist(dir, { version, commit })
  for (const path of unlisted) console.log(`hors manifeste, non publié : ${path}`)
  for (const e of errors) console.error(`verifier-dist : ${e}`)
  if (!errors.length) console.log(`${dir} : fichiers conformes à manifest.json (version ${version}, commit ${commit})`)
  return errors.length ? 1 : 0
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main(process.argv.slice(2))
