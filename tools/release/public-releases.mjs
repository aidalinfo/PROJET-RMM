// Import d'une release PUBLIQUE Sève des agents (issue #210) : télécharge, pour une version, les fichiers
// de chaque canal public (issue #203), les vérifie, puis les range comme un `dist/` de `seve ci download`
// (un dossier par système avec son `manifest.json`) pour que `publish-agents.mjs` applique, sans rien
// changer, ses gardes (une seule version, signature cohérente, Windows signé Azure, APK de production,
// idempotence) et publie par `PUT /agent-releases`.
//
// Vérifications AVANT tout envoi vers l'instance (tout se passe ici, dans un dossier temporaire) :
//   - la page publique donne `files[]` { name, bytes, sha256 } ; le SHA-256 et la taille de chaque fichier
//     téléchargé sont ceux de la page ;
//   - le `manifest.json` du canal (lui-même vérifié contre la page) annonce la même empreinte pour chaque
//     fichier attendu du canal (`select` de la configuration) ;
//   - un fichier attendu absent de la page, une version inconnue du serveur de releases ou une page sans
//     la version demandée sont des erreurs.
// Adresses et canaux : `public-releases.json`, seul fichier qui les contient (surchargeable).
import { createHash } from 'node:crypto'
import { createWriteStream, readFileSync } from 'node:fs'
import { mkdir, writeFile } from 'node:fs/promises'
import { dirname, isAbsolute, join, normalize } from 'node:path'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'

import { PublishError } from './errors.mjs'

export const DEFAULT_PUBLIC_CONFIG = new URL('./public-releases.json', import.meta.url)

const SAFE_NAME = /^[A-Za-z0-9][A-Za-z0-9._+-]{0,254}$/
const SHA256 = /^[0-9a-f]{64}$/
const OSES = new Set(['windows', 'linux', 'macos', 'android'])

/** Lit et valide la configuration des canaux publics ; `baseUrl` la remplace (miroir de l'instance). */
export function loadPublicConfig ({ file = DEFAULT_PUBLIC_CONFIG, baseUrl } = {}) {
  let config
  try {
    config = JSON.parse(readFileSync(file, 'utf8'))
  } catch (error) {
    throw new PublishError(`configuration des releases publiques illisible (${file instanceof URL ? file.pathname : file}) : ${error.message}`)
  }
  const base = String(baseUrl ?? config.baseUrl ?? '').replace(/\/+$/, '')
  let url
  try {
    url = new URL(base)
  } catch {
    throw new PublishError(`URL de base des releases publiques invalide : « ${base} »`)
  }
  const loopback = ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname)
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && loopback)) {
    throw new PublishError(`URL de base des releases publiques hors https : ${base}`)
  }
  const channels = Object.entries(config.channels ?? {})
  if (!channels.length) throw new PublishError('configuration des releases publiques : aucun canal')
  for (const [name, c] of channels) {
    if (!/^[0-9a-f]{32}$/.test(c?.id ?? '') || !OSES.has(c?.os) || typeof c?.select !== 'object' || c.select === null) {
      throw new PublishError(`configuration des releases publiques : canal ${name} invalide (id, os et select attendus)`)
    }
  }
  return { baseUrl: base, channels: channels.map(([name, c]) => ({ name, ...c })) }
}

const sameValue = (wanted, actual) => (Array.isArray(wanted) ? wanted.includes(actual) : wanted === actual)

/** Entrées du manifeste attendues dans le canal (`select`). */
export function selectEntries (manifest, select) {
  return manifest.files.filter((entry) => Object.entries(select).every(([field, wanted]) => sameValue(wanted, entry[field])))
}

async function getJson (doFetch, url, what) {
  const response = await doFetch(url)
  if (response.status === 404) throw new PublishError(`${what} : introuvable (${url})`)
  if (!response.ok) throw new PublishError(`${what} : HTTP ${response.status} (${url})`)
  try {
    return await response.json()
  } catch (error) {
    throw new PublishError(`${what} : réponse illisible (${error.message})`)
  }
}

/** Télécharge `url` dans `path` ; rend `{ sha256, bytes }` calculés pendant la réception. */
async function download (doFetch, url, path, name) {
  const response = await doFetch(url)
  if (!response.ok || !response.body) throw new PublishError(`${name} : téléchargement impossible, HTTP ${response.status} (${url})`)
  const hash = createHash('sha256')
  let bytes = 0
  await mkdir(dirname(path), { recursive: true })
  await pipeline(
    Readable.fromWeb(response.body),
    async function * (source) {
      for await (const chunk of source) {
        hash.update(chunk)
        bytes += chunk.length
        yield chunk
      }
    },
    createWriteStream(path),
  )
  return { sha256: hash.digest('hex'), bytes }
}

/** Chemin d'une entrée du manifeste sous `dir`, sans sortir du dossier. */
function stagedPath (dir, entryPath) {
  const clean = normalize(String(entryPath ?? ''))
  if (!entryPath || isAbsolute(clean) || clean.split(/[\\/]/).includes('..')) throw new PublishError(`chemin de fichier suspect dans le manifeste : ${entryPath}`)
  return join(dir, clean)
}

/**
 * Télécharge et vérifie la release `version` (ou `latest`) de chaque canal dans `dir`.
 * Rend `{ version, sources: { <os>: { dir, manifest } } }`, la forme attendue par `plan()` de publish-agents.mjs.
 */
export async function stagePublicRelease ({ config, version = 'latest', dir, fetch: doFetch = fetch, log = () => {} }) {
  const staged = new Map()
  let resolved = version === 'latest' ? null : version
  for (const channel of config.channels) {
    const at = `${config.baseUrl}/${channel.id}/releases/${encodeURIComponent(resolved ?? 'latest')}`
    const page = await getJson(doFetch, at, `${channel.name} ${resolved ?? 'latest'}`)
    if (!Array.isArray(page.files)) throw new PublishError(`${channel.name} : page sans liste de fichiers`)
    if (!page.version || (resolved && page.version !== resolved)) throw new PublishError(`${channel.name} : la page annonce la version ${page.version}, ${resolved} demandée`)
    resolved ??= page.version
    const pageFile = new Map(page.files.map((f) => [f.name, f]))
    const where = (name) => `${config.baseUrl}/${channel.id}/releases/${encodeURIComponent(resolved)}/files/${encodeURIComponent(name)}`
    const fetchChecked = async (name, path) => {
      if (!SAFE_NAME.test(name)) throw new PublishError(`${channel.name} : nom de fichier inattendu « ${name} »`)
      const announced = pageFile.get(name)
      if (!announced) throw new PublishError(`${channel.name} ${resolved} : fichier manquant sur la page publique : ${name}`)
      if (!SHA256.test(announced.sha256 ?? '')) throw new PublishError(`${channel.name} : SHA-256 absent de la page pour ${name}`)
      const got = await download(doFetch, where(name), path, name)
      if (got.sha256 !== announced.sha256 || got.bytes !== announced.bytes) {
        throw new PublishError(`${channel.name} ${name} : SHA-256 ${got.sha256} (${got.bytes} o), la page publique annonce ${announced.sha256} (${announced.bytes} o)`)
      }
      return announced
    }

    // Le manifeste du canal est vérifié comme un fichier, puis lu.
    const manifestPath = join(dir, '.manifests', channel.name, 'manifest.json')
    await fetchChecked('manifest.json', manifestPath)
    const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'))
    if (manifest.version !== resolved || !Array.isArray(manifest.files)) throw new PublishError(`${channel.name} : manifeste de la version ${manifest.version}, ${resolved} attendue`)
    const expected = selectEntries(manifest, channel.select)
    if (!expected.length) throw new PublishError(`${channel.name} ${resolved} : le manifeste ne contient aucun fichier attendu (${JSON.stringify(channel.select)})`)

    const osDir = join(dir, channel.os)
    const { top, files } = staged.get(channel.os) ?? { top: null, files: [] }
    const { files: _files, ...header } = manifest
    if (top && JSON.stringify(top) !== JSON.stringify(header)) {
      throw new PublishError(`${channel.name} : manifeste incohérent avec les autres canaux ${channel.os} (signature, commit ou version différents)`)
    }
    for (const entry of expected) {
      if (!SHA256.test(entry.sha256 ?? '')) throw new PublishError(`${channel.name} : SHA-256 absent du manifeste pour ${entry.name}`)
      const announced = await fetchChecked(entry.name, stagedPath(osDir, entry.path))
      if (announced.sha256 !== entry.sha256) throw new PublishError(`${channel.name} ${entry.name} : le manifeste annonce ${entry.sha256}, la page publique ${announced.sha256}`)
      files.push(entry)
      log(`vérifié : ${channel.name} ${resolved} ${entry.name} ${entry.sha256}`)
    }
    staged.set(channel.os, { top: header, files })
  }
  const sources = {}
  for (const [os, { top, files }] of staged) {
    const osDir = join(dir, os)
    const manifest = { ...top, files }
    await writeFile(join(osDir, 'manifest.json'), JSON.stringify(manifest))
    sources[os] = { dir: osDir, manifest }
  }
  return { version: resolved, sources }
}
