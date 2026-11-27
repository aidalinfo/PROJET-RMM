// Secrets de la CLI d'amorçage (lot 7, critère 3 ; CDC S11) : AUCUN mot de passe ni jeton en argument de
// ligne de commande (`/proc/<pid>/cmdline` est lisible par tous les comptes de la machine).
//
// Trois sources seulement, pour tout secret :
//   - l'entrée standard (un tube : `printf '%s' "$MDP" | … --password-stdin`) ;
//   - un fichier dont les droits sont vérifiés : refusé s'il est accessible au groupe ou aux autres ;
//   - un secret généré ici et écrit dans un NOUVEAU fichier en 0600 (jamais écrasé, jamais affiché).

import { randomBytes } from 'node:crypto'
import { closeSync, constants, fchmodSync, fstatSync, openSync, readSync, unlinkSync, writeSync } from 'node:fs'

export class SecretError extends Error {
  override name = 'SecretError'
}

/** Longueur minimale d'un mot de passe (celle de la console, `minPasswordLength`). */
export const MIN_PASSWORD_LENGTH = 12
/** Longueur maximale acceptée (Better Auth refuse au-delà de 128). */
export const MAX_PASSWORD_LENGTH = 128

/** D'où vient un secret. `generate` : généré, écrit dans `path` (nouveau fichier 0600). */
export type SecretSource = { from: 'stdin' } | { from: 'file'; path: string } | { from: 'generate'; path: string }

export interface SecretIo {
  /** Lit toute l'entrée standard ; `null` si c'est un terminal (aucun tube). */
  readStdin(): Promise<string | null>
}

/** Première ligne, sans le saut de ligne final (`echo` en ajoute un). */
function firstLine(text: string): string {
  const end = text.search(/\r?\n/)
  return end === -1 ? text : text.slice(0, end)
}

/**
 * Lit un fichier de secret après avoir vérifié ses droits sur le descripteur ouvert (pas de course
 * entre la vérification et la lecture) : refus si le groupe ou les autres ont un droit quelconque.
 */
export function readSecretFile(path: string): string {
  let fd: number
  try {
    fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW)
  } catch (error) {
    const code = (error as NodeJS.ErrnoException).code
    if (code === 'ELOOP') throw new SecretError(`fichier de secret ${path} : lien symbolique refusé`)
    throw new SecretError(`fichier de secret ${path} illisible (${code ?? 'erreur'})`)
  }
  try {
    const stat = fstatSync(fd)
    if (!stat.isFile()) throw new SecretError(`fichier de secret ${path} : ce n'est pas un fichier ordinaire`)
    const mode = stat.mode & 0o777
    if ((mode & 0o077) !== 0) {
      throw new SecretError(
        `fichier de secret ${path} accessible à d'autres comptes (mode ${mode.toString(8).padStart(4, '0')}) : refusé. ` +
          `Corriger par « chmod 600 ${path} ».`,
      )
    }
    if (stat.size > 64 * 1024) throw new SecretError(`fichier de secret ${path} trop gros`)
    const buffer = Buffer.alloc(stat.size)
    let read = 0
    while (read < stat.size) {
      const n = readSync(fd, buffer, read, stat.size - read, read)
      if (n === 0) break
      read += n
    }
    return firstLine(buffer.subarray(0, read).toString('utf8'))
  } finally {
    closeSync(fd)
  }
}

/**
 * Écrit un secret dans un NOUVEAU fichier en 0600. Refuse d'écraser un fichier existant : un secret
 * déjà distribué ne doit pas disparaître en silence.
 */
export function writeSecretFile(path: string, secret: string): void {
  let fd: number
  try {
    fd = openSync(path, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | constants.O_NOFOLLOW, 0o600)
  } catch (error) {
    const code = (error as NodeJS.ErrnoException).code
    if (code === 'EEXIST') throw new SecretError(`le fichier ${path} existe déjà : il n'est jamais écrasé (le déplacer ou choisir un autre chemin)`)
    throw new SecretError(`écriture impossible dans ${path} (${code ?? 'erreur'})`)
  }
  try {
    // Le umask ne peut que retirer des droits ; on fixe quand même 0600 explicitement.
    fchmodSync(fd, 0o600)
    writeSync(fd, `${secret}\n`)
  } finally {
    closeSync(fd)
  }
}

/** Supprime un fichier de secret écrit par cette exécution quand l'opération qui suit échoue. */
export function discardSecretFile(path: string): void {
  try {
    unlinkSync(path)
  } catch {
    // Déjà absent : rien à faire, le secret n'a de toute façon servi à rien.
  }
}

/** Mot de passe aléatoire : 24 octets en base64url (32 caractères, 192 bits). */
export function generatePassword(): string {
  return randomBytes(24).toString('base64url')
}

export function checkPassword(password: string, origin: string): string {
  if (password.length < MIN_PASSWORD_LENGTH) throw new SecretError(`mot de passe (${origin}) : ${MIN_PASSWORD_LENGTH} caractères au moins`)
  if (password.length > MAX_PASSWORD_LENGTH) throw new SecretError(`mot de passe (${origin}) : ${MAX_PASSWORD_LENGTH} caractères au plus`)
  return password
}

/**
 * Obtient un mot de passe depuis sa source. Pour `generate`, le fichier est écrit AVANT la création du
 * compte ; l'appelant le supprime (`discardSecretFile`) si la création échoue.
 */
export async function resolvePassword(source: SecretSource, io: SecretIo): Promise<{ password: string; generatedFile: string | null }> {
  switch (source.from) {
    case 'stdin': {
      const text = await io.readStdin()
      if (text === null) throw new SecretError("mot de passe attendu sur l'entrée standard, par un tube (ex. « printf '%s' \"$MDP\" | … »), pas au clavier")
      return { password: checkPassword(firstLine(text), "entrée standard"), generatedFile: null }
    }
    case 'file':
      return { password: checkPassword(readSecretFile(source.path), source.path), generatedFile: null }
    case 'generate': {
      const password = generatePassword()
      writeSecretFile(source.path, password)
      return { password, generatedFile: source.path }
    }
  }
}

/**
 * Options de ligne de commande qui porteraient un secret en clair : refusées avant toute analyse,
 * avec le moyen correct de passer le secret.
 */
const SECRET_OPTION = /^--?(password|passwd|pass|pwd|secret|token|mot-de-passe|mdp|p)(=.*)?$/i

export function findSecretArgument(argv: readonly string[]): string | null {
  for (const arg of argv) {
    if (arg === '--') return null
    if (SECRET_OPTION.test(arg)) return arg.split('=')[0] ?? arg
  }
  return null
}
