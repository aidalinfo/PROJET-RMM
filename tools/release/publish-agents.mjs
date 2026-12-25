#!/usr/bin/env node
// Publie les binaires et installeurs d'agents d'une release dans les « Versions publiées » d'une
// instance (ADR 0015, docs/exploitation/release.md § 2). Lancé par l'ADMINISTRATEUR DE L'INSTANCE sur
// son poste, après `seve ci download` des artefacts du tag : jamais dans un workflow (aucun secret de
// production en CI).
//
// Sans CLI Sève ni accès au dépôt (instance auto-hébergée, issue #210) : les agents d'une release PUBLIQUE
// se téléchargent, se vérifient (SHA-256 contre la page publique et manifest.json) puis se publient en une
// commande, avec les mêmes gardes que ci-dessous. Adresses et canaux : tools/release/public-releases.json
// (base surchargeable par --public-url ou RMM_PUBLIC_RELEASES_URL, fichier entier par --public-config).
//
//   RMM_JWT=… node tools/release/publish-agents.mjs --from-public --api https://console.exemple.fr/api/v1 \
//     [--version 0.16.0] [--public-url <miroir>] [--public-config <fichier>] [--dry-run]
//
//   RMM_JWT=… node tools/release/publish-agents.mjs --api https://console.exemple.fr/api/v1 \
//     --windows out/agent-windows --linux out/agent-linux --macos out/agent-macos \
//     [--android out/agent-android] [--dry-run]
//
// Chaque dossier est celui qui contient le `manifest.json` de l'artefact (`dist/` de `seve ci download`).
// Le jeton de l'API (JWT de la console d'un administrateur de l'instance, `tools/recette/api.sh token`)
// se lit dans RMM_JWT, JAMAIS en argument (S11 : la ligne de commande est visible de tous les comptes).
//
// Ce qui est publié, par version × système × architecture × type :
//   - Windows : `rmm-agent.exe` x86_64 et aarch64 (binaire = installeur) ;
//   - Linux : binaire nu (auto-mise à jour), paquets `.deb` et `.rpm`, amd64/x86_64 et arm64/aarch64 ;
//   - macOS : le binaire UNIVERSEL, publié pour x86_64 et pour aarch64 (même fichier). L'archive
//     `.tar.gz` et les binaires fins ne sont pas publiés : `rmm-agent install` se copie lui-même ;
//   - Android : l'APK universel (arm64-v8a et x86_64), publié en `binary` pour aarch64 et x86_64 (même
//     fichier), SEULEMENT s'il est signé par la clé de production : manifeste `publishable: true` et
//     `signing: "release"`, sinon tout est refusé avant le moindre envoi (ADR 0020 : un APK de
//     débogage ne pourrait jamais être mis à jour par un APK de production). Publication en
//     production décidée par le commanditaire le 2 décembre 2026 (ADR 0027, point 1).
// Avant tout envoi : SHA-256 local de chaque fichier = celui du manifeste, une seule version pour tous.
// Signature (issue #39) : pour Windows, Linux et macOS, chaque fichier publié déclare la même signature
// que son manifeste (`signed`) : tout signé et vérifié, ou rien. Un manifeste partiellement signé, ou sans
// `signed`, est refusé avant tout envoi. Les systèmes peuvent différer entre eux (macOS signé par le
// certificat interne, ADR 0017 ; Linux non signé). Windows : tant que la signature Azure est active
// (build/agent-windows/signature-azure.conf présent dans le dépôt, ADR 0032), un `rmm-agent.exe` ne se
// publie que signé et vérifié par Azure Artifact Signing (manifeste `signed: true`, `signing: "azure"`).
// Une version retirée (tools/release/versions-retirees.json, issue #75) est refusée avant tout envoi.
// Signature des mises à jour (ADR 0044) : un binaire Windows, Linux ou macOS sans signature détachée valable
// (`update_signatures` du manifeste) pour les clés de crates/agent/update-keys.txt est refusé avant tout envoi.
// Une release antérieure à cette signature se publie depuis le dépôt à son propre tag, après avoir vérifié sur
// `main` qu'elle n'est pas retirée : le registre d'un ancien tag ne connaît pas les retraits postérieurs.
// Idempotent : un fichier déjà publié avec la même empreinte est sauté ; avec une autre, c'est une erreur
// (le serveur refuse de remplacer une version publiée : monter la version).
import { createHash } from 'node:crypto'
import { createReadStream, existsSync, openAsBlob, readFileSync } from 'node:fs'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { PublishError } from './errors.mjs'
import { loadPublicConfig, stagePublicRelease } from './public-releases.mjs'
import { checkUpdateSignatures, loadUpdateKeys } from './sign-update.mjs'
import { assertNotRetired, loadRetired } from './versions-retirees.mjs'

export { PublishError }

/** Lit `<dir>/manifest.json`. */
export function readManifest (dir) {
  try {
    return JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8'))
  } catch (error) {
    throw new PublishError(`${dir}/manifest.json illisible : ${error.message}`)
  }
}

const ARCHES = new Set(['x86_64', 'aarch64'])

/** Configuration publique qui active la signature Windows (ADR 0032) ; sa présence l'exige à la publication. */
export const WINDOWS_SIGNING_CONF = new URL('../../build/agent-windows/signature-azure.conf', import.meta.url)

/** Refuse un artefact Windows non signé par Azure Artifact Signing quand la signature est active. */
function checkWindowsSigned (dir, manifest) {
  if (manifest.signed !== true || manifest.signing !== 'azure') {
    throw new PublishError(`${dir} : agent Windows non signé par Azure Artifact Signing (signed: ${manifest.signed}, signing: ${manifest.signing}) : la signature est active (build/agent-windows/signature-azure.conf), prendre l'artefact d'un run qui a reçu les secrets RMM_WINDOWS_SIGNING_*`)
  }
}

/** Refuse un artefact Android qui n'est pas signé par la clé de production. */
function checkAndroidPublishable (dir, manifest) {
  if (manifest.product !== 'rmm-agent-android') throw new PublishError(`${dir} : manifeste qui n'est pas celui de l'agent Android (${manifest.product})`)
  if (manifest.publishable !== true || manifest.signing !== 'release') {
    throw new PublishError(`${dir} : APK non publiable (publishable: ${manifest.publishable}, signing: ${manifest.signing}) : seul un APK signé par la clé de production se publie`)
  }
}

/** Même signature déclarée par le manifeste et par chacun de ses fichiers publiés (issue #39). */
function checkSigning (dir, manifest, published) {
  if (typeof manifest.signed !== 'boolean') throw new PublishError(`${dir} : manifeste sans champ « signed »`)
  const mixed = published.filter((entry) => entry.signed !== manifest.signed)
  if (mixed.length) {
    throw new PublishError(`${dir} : signature partielle (manifeste signed: ${manifest.signed} ; ${mixed.map((e) => `${e.path} signed: ${e.signed}`).join(', ')}) : tout signé et vérifié, ou rien`)
  }
}

/**
 * Plan de publication à partir des manifestes `{ windows?, linux?, macos?, android? }` (chacun `{ dir, manifest }`).
 * `windowsSigningRequired` : la signature Windows est active (ADR 0032), un exe non signé est refusé.
 * `retired` : versions retirées (versions-retirees.mjs), refusées.
 * `updateKeys` : clés publiques de mise à jour (ADR 0044) ; fournies, elles sont exigées de chaque binaire.
 * Rend `{ version, items: [{ os_family, arch, kind, file_name, path, sha256, size, update_signature }] }`.
 */
export function plan (sources, { windowsSigningRequired = false, retired = [], updateKeys } = {}) {
  const items = []
  const versions = new Set()
  const add = (dir, entry, os_family, arch, kind) => {
    if (!ARCHES.has(arch)) throw new PublishError(`${entry.path} : architecture inconnue ${arch}`)
    if (!/^[0-9a-f]{64}$/.test(entry.sha256 ?? '')) throw new PublishError(`${entry.path} : SHA-256 absent du manifeste`)
    items.push({ os_family, arch, kind, file_name: entry.name, path: join(dir, entry.path), sha256: entry.sha256, size: entry.size, update_signature: kind === 'binary' ? entry.update_signatures?.[`${os_family}/${arch}`] : undefined })
  }
  for (const [os, source] of Object.entries(sources)) {
    if (!source) continue
    const { dir, manifest } = source
    if (!manifest?.version || !Array.isArray(manifest.files)) throw new PublishError(`${dir} : manifeste sans version ni fichiers`)
    if (os === 'android') checkAndroidPublishable(dir, manifest)
    if (os === 'windows' && windowsSigningRequired) checkWindowsSigned(dir, manifest)
    versions.add(manifest.version)
    const published = []
    for (const entry of manifest.files) {
      if (os === 'windows') {
        published.push(entry)
        add(dir, entry, 'windows', String(entry.target ?? '').split('-')[0], 'binary')
      } else if (os === 'linux') {
        if (!['binary', 'deb', 'rpm'].includes(entry.kind)) continue
        published.push(entry)
        add(dir, entry, 'linux', entry.arch, entry.kind)
      } else if (os === 'macos') {
        if (entry.kind !== 'binary' || entry.arch !== 'universal') continue
        published.push(entry)
        add(dir, entry, 'macos', 'x86_64', 'binary')
        add(dir, entry, 'macos', 'aarch64', 'binary')
      } else if (os === 'android') {
        if (entry.kind !== 'apk') continue
        if (entry.signing !== 'release' || !String(entry.name ?? '').endsWith('.apk')) {
          throw new PublishError(`${entry.path} : APK non publiable (signing: ${entry.signing})`)
        }
        add(dir, entry, 'android', 'aarch64', 'binary')
        add(dir, entry, 'android', 'x86_64', 'binary')
      } else {
        throw new PublishError(`système inconnu : ${os}`)
      }
    }
    if (os !== 'android') {
      checkSigning(dir, manifest, published)
      if (updateKeys) {
        if (!updateKeys.length) throw new PublishError('crates/agent/update-keys.txt est vide : aucune signature de mise à jour vérifiable (ADR 0044)')
        for (const entry of published) checkUpdateSignatures(updateKeys, os, manifest.version, entry)
      }
    }
  }
  if (versions.size !== 1) throw new PublishError(`une seule version attendue dans les manifestes, trouvé : ${[...versions].join(', ') || 'aucune'}`)
  assertNotRetired([...versions][0], retired)
  if (!items.length) throw new PublishError('rien à publier')
  return { version: [...versions][0], items }
}

/** SHA-256 hexadécimal d'un fichier, en flux. */
export function sha256File (path) {
  return new Promise((resolve, reject) => {
    const hash = createHash('sha256')
    createReadStream(path).on('data', (chunk) => hash.update(chunk)).on('error', reject).on('end', () => resolve(hash.digest('hex')))
  })
}

const key = (r) => `${r.version}|${r.os_family}|${r.arch}|${r.kind ?? 'binary'}`

const OLD_SERVER = 'ce serveur ne transmet pas la signature des mises à jour (ADR 0044) : le mettre à jour avant de publier les agents'

/** Publie le plan ; `log` reçoit une ligne par fichier. Rend `{ published, skipped }`. */
export async function publish ({ api, token, plan: { version, items }, dryRun = false, fetch: doFetch = fetch, log = console.log }) {
  for (const item of items) {
    const actual = await sha256File(item.path)
    if (actual !== item.sha256) throw new PublishError(`${item.path} : SHA-256 ${actual}, le manifeste annonce ${item.sha256}`)
  }
  const base = api.replace(/\/+$/, '')
  if (dryRun) {
    for (const item of items) log(`à publier : ${version} ${item.os_family}/${item.arch}/${item.kind} ${item.file_name} ${item.sha256}`)
    return { published: 0, skipped: 0 }
  }
  if (!token) throw new PublishError('RMM_JWT absent : jeton d’API d’un administrateur de l’instance (tools/recette/api.sh token)')
  const headers = { Authorization: `Bearer ${token}` }
  const listed = await doFetch(`${base}/agent-releases`, { headers })
  if (!listed.ok) throw new PublishError(`liste des versions publiées : HTTP ${listed.status}`)
  const existing = new Map(((await listed.json()).items ?? []).map((r) => [key(r), r]))
  const signs = items.some((item) => item.update_signature)
  if (signs && [...existing.values()].some((r) => !('update_signature' in r))) throw new PublishError(OLD_SERVER)
  let published = 0
  let skipped = 0
  for (const item of items) {
    const already = existing.get(key({ version, ...item }))
    if (already) {
      if (already.sha256 !== item.sha256) throw new PublishError(`${version} ${item.os_family}/${item.arch}/${item.kind} déjà publiée avec une autre empreinte (${already.sha256}) : monter la version`)
      if (item.update_signature && already.update_signature !== item.update_signature) {
        throw new PublishError(`${version} ${item.os_family}/${item.arch}/${item.kind} déjà publiée ${already.update_signature ? 'avec une autre signature' : 'sans signature'} de mise à jour : la retirer dans la console, puis relancer`)
      }
      log(`déjà publié : ${version} ${item.os_family}/${item.arch}/${item.kind} ${item.file_name}`)
      skipped++
      continue
    }
    const query = new URLSearchParams({ version, os_family: item.os_family, arch: item.arch, kind: item.kind, file_name: item.file_name })
    if (item.update_signature) query.set('signature', item.update_signature)
    const response = await doFetch(`${base}/agent-releases?${query}`, {
      method: 'PUT',
      headers: { ...headers, 'Content-Type': 'application/octet-stream' },
      body: await openAsBlob(item.path),
    })
    if (response.status !== 201) {
      const text = await response.text()
      throw new PublishError(`${item.file_name} (${item.os_family}/${item.arch}/${item.kind}) : HTTP ${response.status} ${text}`)
    }
    const release = await response.json()
    if (release.sha256 !== item.sha256) throw new PublishError(`${item.file_name} : le serveur a calculé ${release.sha256}, attendu ${item.sha256}`)
    if (item.update_signature && release.update_signature !== item.update_signature) throw new PublishError(`${item.file_name} : version publiée sans sa signature, la retirer dans la console ; ${OLD_SERVER}`)
    log(`publié : ${version} ${item.os_family}/${item.arch}/${item.kind} ${item.file_name}`)
    published++
  }
  return { published, skipped }
}

export function parseArgs (argv) {
  const options = { dryRun: false, fromPublic: false }
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]
    if (arg === '--dry-run') options.dryRun = true
    else if (arg === '--from-public') options.fromPublic = true
    else if (['--api', '--windows', '--linux', '--macos', '--android', '--version', '--public-url', '--public-config'].includes(arg)) {
      const value = argv[++i]
      if (!value) throw new PublishError(`${arg} : valeur manquante`)
      options[arg.slice(2).replace(/-(\w)/g, (_, c) => c.toUpperCase())] = value
    } else throw new PublishError(`option inconnue : ${arg}`)
  }
  if (!options.api) throw new PublishError('--api <https://…/api/v1> requis')
  const local = options.windows || options.linux || options.macos || options.android
  if (options.fromPublic && local) throw new PublishError('--from-public ne se combine pas avec --windows, --linux, --macos, --android')
  if (!options.fromPublic && (options.version || options.publicUrl || options.publicConfig)) throw new PublishError('--version, --public-url et --public-config demandent --from-public')
  if (options.fromPublic) return options
  if (!options.windows && !options.linux && !options.macos && !options.android) throw new PublishError('au moins un de --windows, --linux, --macos, --android')
  return options
}

/** Sources locales (`--windows`…) ou release publique téléchargée et vérifiée dans `scratch`. */
async function collectSources (options, scratch) {
  if (options.fromPublic) {
    const config = loadPublicConfig({ file: options.publicConfig, baseUrl: options.publicUrl ?? (process.env.RMM_PUBLIC_RELEASES_URL || undefined) })
    return (await stagePublicRelease({ config, version: options.version, dir: scratch, log: console.log })).sources
  }
  const sources = {}
  for (const os of ['windows', 'linux', 'macos', 'android']) {
    if (options[os]) sources[os] = { dir: options[os], manifest: readManifest(options[os]) }
  }
  return sources
}

async function main () {
  let scratch
  try {
    const options = parseArgs(process.argv.slice(2))
    const retired = loadRetired()
    if (options.fromPublic) scratch = await mkdtemp(join(tmpdir(), 'rmm-public-release-'))
    const sources = await collectSources(options, scratch)
    const result = await publish({ api: options.api, token: process.env.RMM_JWT, plan: plan(sources, { windowsSigningRequired: existsSync(WINDOWS_SIGNING_CONF), retired, updateKeys: loadUpdateKeys() }), dryRun: options.dryRun })
    if (!options.dryRun) console.log(`${result.published} publié(s), ${result.skipped} déjà présent(s)`)
  } catch (error) {
    console.error(error instanceof PublishError ? error.message : error)
    process.exitCode = 1
  } finally {
    if (scratch) await rm(scratch, { recursive: true, force: true })
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) await main()
