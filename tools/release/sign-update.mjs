#!/usr/bin/env node
// Signature détachée des mises à jour de l'agent (docs/adr/0044-signature-detachee-des-mises-a-jour.md) :
// Ed25519 sur un message qui lie l'empreinte et la taille d'un binaire à sa version et à sa cible. L'agent
// la vérifie avant toute mise à jour automatique (crates/agent/src/update/signature.rs, même message).
//
//   node tools/release/sign-update.mjs keygen --out <fichier neuf> [--name courante]
//       crée une clé, écrit la clé PRIVÉE dans le fichier (0600, jamais affichée) et affiche la ligne
//       publique à coller dans crates/agent/update-keys.txt ;
//   node tools/release/sign-update.mjs sign --os windows|linux|macos --dist <dossier> [--key-file <fichier>] [--optional]
//       signe les binaires de mise à jour de <dossier>/manifest.json (champ `update_signatures`). Clé lue
//       dans --key-file, sinon dans RMM_AGENT_UPDATE_SIGNING_KEY, JAMAIS en argument (S11). --optional :
//       sans clé, ne signe rien et réussit (construction de recette) ;
//   node tools/release/sign-update.mjs verify --os … --dist <dossier>
//       vérifie ces signatures avec les clés publiques du dépôt ;
//   node tools/release/sign-update.mjs check-release
//       garde du tag : clés publiques courante et de secours présentes.
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign as edSign, verify as edVerify } from 'node:crypto'
import { chmodSync, createReadStream, readFileSync, renameSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

import { PublishError } from './errors.mjs'

export const KEY_ENV = 'RMM_AGENT_UPDATE_SIGNING_KEY'
export const ROOT = fileURLToPath(new URL('../../', import.meta.url))
export const KEYS_FILE = 'crates/agent/update-keys.txt'
const VERSION = /^[0-9A-Za-z][0-9A-Za-z.+_-]{0,63}$/
const SHA256 = /^[0-9a-f]{64}$/
const TARGET = /^(windows|linux|macos)\/(x86_64|aarch64)$/

/** Message signé (ADR 0044 § 1). */
export function updateMessage ({ version, target, size, sha256 }) {
  const parts = TARGET.exec(target)
  if (!VERSION.test(version ?? '')) throw new PublishError(`version non signable : ${version}`)
  if (!parts) throw new PublishError(`cible non signable : ${target}`)
  if (!Number.isSafeInteger(size) || size <= 0) throw new PublishError(`taille non signable : ${size}`)
  if (!SHA256.test(sha256 ?? '')) throw new PublishError(`SHA-256 non signable : ${sha256}`)
  return `palmi-agent-update-v1\nversion=${version}\nos=${parts[1]}\narch=${parts[2]}\nsize=${size}\nsha256=${sha256}\n`
}

/** Cibles d'une entrée de manifeste qui sert de mise à jour automatique ; vide pour les autres fichiers. */
export function updateTargets (os, entry) {
  if (os === 'windows') return [`windows/${String(entry.target ?? '').split('-')[0]}`]
  if (os === 'linux') return entry.kind === 'binary' ? [`linux/${entry.arch}`] : []
  if (os === 'macos') return entry.kind === 'binary' && entry.arch === 'universal' ? ['macos/x86_64', 'macos/aarch64'] : []
  throw new PublishError(`système sans signature de mise à jour : ${os}`)
}

const publicKeyObject = (hex) => createPublicKey({ format: 'jwk', key: { kty: 'OKP', crv: 'Ed25519', x: Buffer.from(hex, 'hex').toString('base64url') } })
const publicHex = (key) => Buffer.from(createPublicKey(key).export({ format: 'jwk' }).x, 'base64url').toString('hex')

/** Clés publiques de `text` : `<nom> <64 chiffres hexadécimaux>` par ligne, `#` et lignes vides ignorés. */
export function parseUpdateKeys (text) {
  const keys = []
  for (const [index, raw] of text.split('\n').entries()) {
    const line = raw.trim()
    if (!line || line.startsWith('#')) continue
    const [name, hex, ...rest] = line.split(/\s+/)
    if (rest.length || !/^[0-9a-fA-F]{64}$/.test(hex ?? '')) throw new PublishError(`${KEYS_FILE} ligne ${index + 1} : « <nom> <64 chiffres hexadécimaux> » attendu`)
    const value = hex.toLowerCase()
    if (keys.some((k) => k.name === name || k.hex === value)) throw new PublishError(`${KEYS_FILE} ligne ${index + 1} : nom ou clé en double`)
    keys.push({ name, hex: value, key: publicKeyObject(value) })
  }
  return keys
}

export const loadUpdateKeys = (root = ROOT) => parseUpdateKeys(readFileSync(join(root, KEYS_FILE), 'utf8'))

/** Nom de la clé qui a signé `fields`, ou `null`. */
export function verifyUpdate (keys, fields, signature) {
  const hex = /^v1:([0-9a-f]{128})$/.exec(signature ?? '')?.[1]
  if (!hex) return null
  const message = Buffer.from(updateMessage(fields))
  return keys.find((k) => edVerify(null, message, k.key, Buffer.from(hex, 'hex')))?.name ?? null
}

/** Refuse une entrée publiée sans signature valable pour chacune de ses cibles. */
export function checkUpdateSignatures (keys, os, version, entry) {
  for (const target of updateTargets(os, entry)) {
    const signature = entry.update_signatures?.[target]
    if (!signature) throw new PublishError(`${entry.path} : signature de mise à jour absente pour ${version} ${target} (ADR 0044)`)
    if (!verifyUpdate(keys, { version, target, size: entry.size, sha256: entry.sha256 }, signature)) {
      throw new PublishError(`${entry.path} : signature de mise à jour non valable pour ${version} ${target} avec les clés de ${KEYS_FILE} (ADR 0044)`)
    }
  }
}

/** Crée une clé : la privée dans `out` (0600, fichier neuf). Rend la ligne publique seulement. */
export function keygen ({ out, name = 'courante' }) {
  if (!/^[A-Za-z0-9._-]+$/.test(name)) throw new PublishError(`nom de clé invalide : ${name}`)
  const { privateKey } = generateKeyPairSync('ed25519')
  try {
    writeFileSync(out, `${privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64')}\n`, { flag: 'wx', mode: 0o600 })
  } catch (error) {
    if (error.code === 'EEXIST') throw new PublishError(`${out} existe déjà : choisir un fichier neuf (rien n'est écrasé)`)
    throw new PublishError(`${out} : écriture impossible (${error.code})`)
  }
  chmodSync(out, 0o600)
  return `${name} ${publicHex(privateKey)}`
}

/** Clé privée depuis un fichier ou l'environnement ; `null` si aucune n'est donnée. N'affiche jamais la valeur. */
export function loadPrivateKey ({ keyFile, env = process.env }) {
  let text
  if (keyFile) {
    if (process.platform !== 'win32' && statSync(keyFile).mode & 0o077) throw new PublishError(`${keyFile} : lisible par d'autres comptes, faire chmod 600`)
    text = readFileSync(keyFile, 'utf8')
  } else {
    text = env[KEY_ENV]
  }
  if (!text?.trim()) return null
  let key
  try {
    key = createPrivateKey({ key: Buffer.from(text.trim(), 'base64'), format: 'der', type: 'pkcs8' })
  } catch {
    key = null // message sans la cause : elle pourrait citer la valeur lue.
  }
  if (key?.asymmetricKeyType !== 'ed25519') throw new PublishError('clé privée de mise à jour illisible : contenu du fichier créé par « keygen » attendu')
  return key
}

async function fileFacts (path) {
  const hash = createHash('sha256')
  let size = 0
  for await (const chunk of createReadStream(path)) {
    hash.update(chunk)
    size += chunk.length
  }
  return { size, sha256: hash.digest('hex') }
}

function readDist (dist) {
  const path = join(dist, 'manifest.json')
  let manifest
  try {
    manifest = JSON.parse(readFileSync(path, 'utf8'))
  } catch (error) {
    throw new PublishError(`${path} illisible : ${error.message}`)
  }
  if (!manifest.version || !Array.isArray(manifest.files)) throw new PublishError(`${path} : manifeste sans version ni fichiers`)
  return { path, manifest }
}

/** Signe les binaires de mise à jour de `dist` ; rend le nombre de signatures posées. */
export async function signDist ({ os, dist, privateKey, keys }) {
  const mine = publicHex(privateKey)
  const signer = keys.find((k) => k.hex === mine)
  if (!signer) throw new PublishError(`la clé de signature n'est pas dans ${KEYS_FILE} : aucun agent n'accepterait ce binaire`)
  const { path, manifest } = readDist(dist)
  let count = 0
  for (const entry of manifest.files) {
    const targets = updateTargets(os, entry)
    if (!targets.length) continue
    const actual = await fileFacts(join(dist, entry.path))
    if (actual.sha256 !== entry.sha256 || actual.size !== entry.size) throw new PublishError(`${entry.path} : fichier différent du manifeste, rien n'est signé`)
    entry.update_signatures = {}
    for (const target of targets) {
      const message = updateMessage({ version: manifest.version, target, ...actual })
      entry.update_signatures[target] = `v1:${edSign(null, Buffer.from(message), privateKey).toString('hex')}`
      count++
    }
    checkUpdateSignatures(keys, os, manifest.version, entry)
  }
  if (!count) throw new PublishError(`${path} : aucun binaire de mise à jour à signer`)
  writeFileSync(`${path}.tmp`, `${JSON.stringify(manifest, null, 2)}\n`)
  renameSync(`${path}.tmp`, path)
  return { count, signer: signer.name }
}

/** Vérifie les signatures de `dist`. */
export function verifyDist ({ os, dist, keys }) {
  const { path, manifest } = readDist(dist)
  const signed = manifest.files.filter((entry) => updateTargets(os, entry).length)
  if (!signed.length) throw new PublishError(`${path} : aucun binaire de mise à jour`)
  for (const entry of signed) checkUpdateSignatures(keys, os, manifest.version, entry)
  return signed.length
}

/** Garde du tag : un agent livré doit pouvoir recevoir la version suivante. */
export function checkRelease (root = ROOT) {
  const keys = loadUpdateKeys(root)
  if (!keys.length) throw new PublishError(`${KEYS_FILE} est vide : poser les clés publiques avant une release (ADR 0044 § 3)`)
  if (keys.length < 2) throw new PublishError(`${KEYS_FILE} : clé courante et clé de secours attendues, une seule trouvée (ADR 0044 § 3)`)
  return keys.map((k) => k.name)
}

function parseArgs (argv) {
  const [command, ...rest] = argv
  const allowed = { keygen: ['--out', '--name'], sign: ['--os', '--dist', '--key-file', '--optional'], verify: ['--os', '--dist'], 'check-release': [] }[command]
  if (!allowed) throw new PublishError('commande attendue : keygen, sign, verify ou check-release')
  const options = { command }
  for (let i = 0; i < rest.length; i++) {
    if (!allowed.includes(rest[i])) throw new PublishError(`option inconnue pour ${command} : elle n'est pas affichée (une clé ne se passe jamais en argument)`)
    if (rest[i] === '--optional') { options.optional = true; continue }
    const name = rest[i].slice(2).replace(/-(\w)/g, (_, c) => c.toUpperCase())
    options[name] = rest[++i]
    if (!options[name]) throw new PublishError(`${rest[i - 1]} : valeur manquante`)
  }
  for (const needed of { keygen: ['out'], sign: ['os', 'dist'], verify: ['os', 'dist'], 'check-release': [] }[command]) {
    if (!options[needed]) throw new PublishError(`--${needed} requis`)
  }
  return options
}

async function main () {
  try {
    const options = parseArgs(process.argv.slice(2))
    if (options.command === 'keygen') {
      const line = keygen(options)
      console.log(`clé privée écrite : ${options.out} (0600). La garder hors du dépôt.`)
      console.log(`ligne publique à coller dans ${KEYS_FILE} :\n${line}`)
      console.log(`clé courante seulement, dépôt en CI (la clé de secours n'y va jamais) :\n  seve secrets set projet-rmm ${KEY_ENV} --usage livraison < ${options.out}`)
    } else if (options.command === 'sign') {
      const privateKey = loadPrivateKey(options)
      if (!privateKey) {
        if (!options.optional) throw new PublishError(`clé de signature absente : ${KEY_ENV} (secret de livraison) ou --key-file`)
        console.log(`${KEY_ENV} absent : mises à jour NON signées, artefact non publiable (ADR 0044)`)
        return
      }
      const { count, signer } = await signDist({ ...options, privateKey, keys: loadUpdateKeys() })
      console.log(`${count} signature(s) de mise à jour posée(s) par la clé « ${signer} »`)
    } else if (options.command === 'verify') {
      console.log(`${verifyDist({ ...options, keys: loadUpdateKeys() })} binaire(s) : signatures de mise à jour valables`)
    } else {
      console.log(`clés de mise à jour : ${checkRelease().join(', ')}`)
    }
  } catch (error) {
    console.error(error instanceof PublishError ? error.message : error)
    process.exitCode = 1
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) await main()
