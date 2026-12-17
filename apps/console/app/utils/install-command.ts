// Commandes d'installation de l'agent par système (ADR 0015 ; docs/exploitation/binaires-agent.md §5,
// agent-linux.md §2, agent-macos.md §3).
//
// Le jeton d'enrôlement n'est **jamais un argument** (S11) : la commande le lit au clavier
// (`Read-Host` sous Windows, `read -rs` sous Linux et macOS, sans écho), puis le passe sur l'entrée
// standard de l'agent (`--enrollment-token-file -`, par `printf`, commande interne du shell : il
// n'apparaît pas dans la liste des processus). Il n'est ni dans l'historique, ni dans le texte copié.
//
// Chaque commande tient sur **une seule ligne** : collée dans un terminal, elle est lue en entier avant
// de s'exécuter, si bien que la lecture du jeton n'avale pas la suite du texte collé.

/** Chemin du WebSocket des agents sur la passerelle (crates/server-gateway, `AGENT_PATH`). */
export const AGENT_WS_PATH = '/agent'

/** URL du plan agent donnée à l'installation : `wss://agents.exemple.fr` → `wss://agents.exemple.fr/agent`. */
export function agentServerUrl(agentUrl: string): string | null {
  const text = agentUrl.trim()
  let url: URL
  try {
    url = new URL(text)
  } catch {
    return null
  }
  if (url.protocol !== 'wss:') return null
  if (url.pathname === '' || url.pathname === '/') url.pathname = AGENT_WS_PATH
  return url.toString()
}

// PowerShell lit aussi les apostrophes et guillemets typographiques (‘ ’ ‚ ‛, “ ” „) comme des délimiteurs :
// « Jeton d’enrôlement » entre apostrophes fermerait la chaîne au `’`.

/** Chaîne entre apostrophes pour PowerShell : chaque apostrophe, droite ou typographique, est doublée. */
function psQuote(text: string): string {
  return `'${text.replace(/['‘’‚‛]/g, '$&$&')}'`
}

/** Chaîne entre guillemets doubles pour PowerShell : guillemets, `$` et accent grave précédés d'un accent grave. */
export function psDoubleQuote(text: string): string {
  return `"${text.replace(/["“”„$`]/g, '`$&')}"`
}

/** Chaîne entre apostrophes pour sh, bash et zsh : `'` devient `'\''`. */
export function shQuote(text: string): string {
  return `'${text.replace(/'/g, `'\\''`)}'`
}

export interface InstallInfo {
  agent_url?: string | null
  server_cert_fingerprint?: string | null
}

/** Système, architecture et type de fichier d'un installeur (catalogue des versions publiées). */
export type InstallOs = 'windows' | 'linux' | 'macos'
export type InstallArch = 'x86_64' | 'aarch64'
export type InstallKind = 'binary' | 'deb' | 'rpm'

export interface InstallTarget {
  /** Clé stable (sélecteur, libellé i18n `enrollment.install.targets.<key>`). */
  key: string
  os: InstallOs
  arch: InstallArch
  kind: InstallKind
  /** Nom de fichier supposé quand aucune version n'est publiée (aucun pour un paquet Linux). */
  defaultFileName: string | null
}

/** Choix proposés au technicien : l'installeur de chaque système (ADR 0015). */
export const INSTALL_TARGETS: readonly InstallTarget[] = [
  { key: 'windows-x64', os: 'windows', arch: 'x86_64', kind: 'binary', defaultFileName: 'rmm-agent.exe' },
  { key: 'windows-arm64', os: 'windows', arch: 'aarch64', kind: 'binary', defaultFileName: 'rmm-agent.exe' },
  { key: 'debian-amd64', os: 'linux', arch: 'x86_64', kind: 'deb', defaultFileName: null },
  { key: 'debian-arm64', os: 'linux', arch: 'aarch64', kind: 'deb', defaultFileName: null },
  { key: 'rhel-x86_64', os: 'linux', arch: 'x86_64', kind: 'rpm', defaultFileName: null },
  { key: 'rhel-aarch64', os: 'linux', arch: 'aarch64', kind: 'rpm', defaultFileName: null },
  { key: 'macos-arm64', os: 'macos', arch: 'aarch64', kind: 'binary', defaultFileName: 'rmm-agent' },
  { key: 'macos-x64', os: 'macos', arch: 'x86_64', kind: 'binary', defaultFileName: 'rmm-agent' },
]

/** Nom de fichier utilisable tel quel dans une commande (aucun caractère à échapper). */
export const isSafeFileName = (name: string): boolean => /^[A-Za-z0-9][A-Za-z0-9._+-]{0,254}$/.test(name)

/** URL et empreinte validées, ou `null` : jamais de commande trompeuse. */
function serverArgs(info: InstallInfo): { url: string; pin: string } | null {
  const url = info.agent_url ? agentServerUrl(info.agent_url) : null
  const pin = info.server_cert_fingerprint?.trim()
  if (!url || !pin || !/^[0-9A-Fa-f:]+$/.test(pin)) return null
  return { url, pin }
}

/** Commande PowerShell (invite administrateur) ; `null` si le serveur n'a pas l'URL ou l'empreinte. */
export function buildInstallCommand(info: InstallInfo, tokenPrompt: string, fileName = 'rmm-agent.exe'): string | null {
  const args = serverArgs(info)
  if (!args || !isSafeFileName(fileName)) return null
  return `$token = Read-Host -Prompt ${psDoubleQuote(tokenPrompt)}; $token | .\\${fileName} install --server-url ${psQuote(args.url)} --pin ${psQuote(args.pin)} --enrollment-token-file -`
}

/** Lecture du jeton sans écho (bash et zsh), puis `sudo <agent> install` qui le lit sur l'entrée standard. */
function unixEnroll(agent: string, args: { url: string; pin: string }, tokenPrompt: string): string {
  return `printf '%s' ${shQuote(`${tokenPrompt} : `)} && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo ${agent} install --server-url ${shQuote(args.url)} --pin ${shQuote(args.pin)} --enrollment-token-file -; unset RMM_TOKEN`
}

/**
 * Linux : installation du paquet (`apt-get` pour un `.deb`, `dnf` pour un `.rpm`) puis enrôlement
 * (`rmm-agent install`, agent-linux.md §2). Sans nom de paquet (aucune version publiée), seulement
 * l'enrôlement, à lancer une fois le paquet installé.
 */
export function buildLinuxInstallCommand(info: InstallInfo, kind: 'deb' | 'rpm', fileName: string | null, tokenPrompt: string): string | null {
  const args = serverArgs(info)
  if (!args) return null
  const enroll = unixEnroll('rmm-agent', args, tokenPrompt)
  if (!fileName) return enroll
  if (!isSafeFileName(fileName)) return null
  const manager = kind === 'deb' ? 'apt-get' : 'dnf'
  return `sudo ${manager} install -y ./${fileName} && ${enroll}`
}

/**
 * macOS : le binaire universel téléchargé (agent non signé, non notarisé). Retrait de l'attribut de
 * quarantaine posé par le navigateur (agent-macos.md §3.2), droit d'exécution, puis
 * `rmm-agent install`, qui se copie dans `/Library/Application Support/rmm-agent` et charge le démon.
 */
export function buildMacosInstallCommand(info: InstallInfo, fileName: string, tokenPrompt: string): string | null {
  const args = serverArgs(info)
  if (!args || !isSafeFileName(fileName)) return null
  return `xattr -d com.apple.quarantine ./${fileName} 2>/dev/null; chmod +x ./${fileName} && ${unixEnroll(`./${fileName}`, args, tokenPrompt)}`
}

/** Commande d'installation pour une cible ; `fileName` : celui de la version publiée, s'il y en a une. */
export function buildTargetInstallCommand(info: InstallInfo, target: InstallTarget, fileName: string | null, tokenPrompt: string): string | null {
  const name = fileName ?? target.defaultFileName
  switch (target.os) {
    case 'windows':
      return name ? buildInstallCommand(info, tokenPrompt, name) : null
    case 'macos':
      return name ? buildMacosInstallCommand(info, name, tokenPrompt) : null
    case 'linux':
      return buildLinuxInstallCommand(info, target.kind === 'rpm' ? 'rpm' : 'deb', name, tokenPrompt)
  }
}

// ---------------------------------------------------------------- déploiement scripté (issue #210)

/**
 * Fichier où l'administrateur dépose le jeton avant un déploiement scripté (GPO, Intune, Ansible, MDM) :
 * lisible du seul administrateur (`C:\ProgramData` et `/etc` du compte administrateur ; ACL ou `chmod 600`
 * à poser, docs/exploitation/deploiement-en-masse.md). Le jeton n'est jamais dans la commande : l'agent
 * le lit dans ce fichier (`--enrollment-token-file`), qui est supprimé juste après l'installation.
 */
export const TOKEN_FILE_PATHS: Record<InstallOs, string> = {
  windows: 'C:\\ProgramData\\rmm-enrollment.token',
  linux: '/etc/rmm-enrollment.token',
  macos: '/etc/rmm-enrollment.token',
}

/**
 * Variante non interactive de la commande d'installation : aucune saisie, jeton lu dans `tokenFile` puis
 * fichier supprimé (même si l'installation échoue). `null` si le serveur n'a pas l'URL ou l'empreinte.
 * Une seule ligne, comme la variante interactive.
 */
export function buildScriptedInstallCommand(info: InstallInfo, target: InstallTarget, fileName: string | null, tokenFile: string = TOKEN_FILE_PATHS[target.os]): string | null {
  const args = serverArgs(info)
  const name = fileName ?? target.defaultFileName
  if (!args) return null
  if (target.os === 'windows') {
    if (!name || !isSafeFileName(name)) return null
    const file = psQuote(tokenFile)
    return `try { .\\${name} install --server-url ${psQuote(args.url)} --pin ${psQuote(args.pin)} --enrollment-token-file ${file} } finally { Remove-Item -Force -ErrorAction SilentlyContinue ${file} }`
  }
  const enroll = (agent: string) => `sudo ${agent} install --server-url ${shQuote(args.url)} --pin ${shQuote(args.pin)} --enrollment-token-file ${shQuote(tokenFile)}; sudo rm -f ${shQuote(tokenFile)}`
  if (target.os === 'macos') {
    if (!name || !isSafeFileName(name)) return null
    return `xattr -d com.apple.quarantine ./${name} 2>/dev/null; chmod +x ./${name} && ${enroll(`./${name}`)}`
  }
  if (!name) return enroll('rmm-agent')
  if (!isSafeFileName(name)) return null
  return `sudo ${target.kind === 'rpm' ? 'dnf' : 'apt-get'} install -y ./${name} && ${enroll('rmm-agent')}`
}

/**
 * URL de l'API de l'instance, dérivée de la console en cours : `NUXT_PUBLIC_RMM_API_BASE` si elle est
 * renseignée, sinon l'origine de la page (le proxy inverse route `/api/v1`). Jamais écrite en dur.
 */
export function deriveApiUrl(apiBase: string | null | undefined, origin: string): string | null {
  const base = (apiBase ?? '').trim().replace(/\/+$/, '') || origin.trim().replace(/\/+$/, '')
  try {
    const url = new URL(base)
    if (url.protocol !== 'https:' && url.protocol !== 'http:') return null
    return `${url.origin}${url.pathname === '/' ? '' : url.pathname.replace(/\/+$/, '')}/api/v1`
  } catch {
    return null
  }
}

/**
 * Importe les agents des releases publiques dans le catalogue de l'instance (`tools/release/publish-agents.mjs
 * --from-public`, à lancer depuis une copie du dépôt, Node 20 ou plus). Le jeton d'API de l'administrateur de
 * l'instance est lu au clavier sans écho puis passé par l'environnement : jamais en argument (S11).
 */
export function buildImportCommand(apiUrl: string | null, jwtPrompt: string): string | null {
  if (!apiUrl) return null
  return `printf '%s' ${shQuote(`${jwtPrompt} : `)} && IFS= read -rs RMM_JWT && echo && export RMM_JWT && node tools/release/publish-agents.mjs --from-public --api ${shQuote(apiUrl)}; unset RMM_JWT`
}

/** Commande qui affiche le SHA-256 du fichier téléchargé, à comparer à celui de la console. */
export function buildVerifyCommand(os: InstallOs, fileName: string): string | null {
  if (!isSafeFileName(fileName)) return null
  switch (os) {
    case 'windows':
      return `(Get-FileHash .\\${fileName} -Algorithm SHA256).Hash.ToLower()`
    case 'linux':
      return `sha256sum ./${fileName}`
    case 'macos':
      return `shasum -a 256 ./${fileName}`
  }
}

/** Compare deux versions SemVer (`1.2.3-rc.1`) ; une version illisible passe avant les autres. */
export function compareVersions(a: string, b: string): number {
  const parse = (v: string) => {
    const m = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+.*)?$/.exec(v)
    return m ? { core: [Number(m[1]), Number(m[2]), Number(m[3])], pre: m[4] ?? null } : null
  }
  const pa = parse(a)
  const pb = parse(b)
  if (!pa || !pb) return pa ? 1 : pb ? -1 : a.localeCompare(b)
  for (let i = 0; i < 3; i++) {
    const d = (pa.core[i] ?? 0) - (pb.core[i] ?? 0)
    if (d !== 0) return d
  }
  if (pa.pre === pb.pre) return 0
  if (pa.pre === null) return 1
  if (pb.pre === null) return -1
  const xa = pa.pre.split('.')
  const xb = pb.pre.split('.')
  for (let i = 0; i < Math.max(xa.length, xb.length); i++) {
    const u = xa[i]
    const v = xb[i]
    if (u === undefined) return -1
    if (v === undefined) return 1
    const nu = /^\d+$/.test(u)
    const nv = /^\d+$/.test(v)
    if (nu && nv && Number(u) !== Number(v)) return Number(u) - Number(v)
    if (nu !== nv) return nu ? -1 : 1
    if (u !== v) return u < v ? -1 : 1
  }
  return 0
}

export interface PublishedFile {
  id: string
  version: string
  os_family: InstallOs
  arch: InstallArch
  kind: InstallKind
  file_name: string
  sha256: string
  size_bytes: number
  retired_at?: string | null
}

/** Dernière version active (ordre SemVer, pas date de publication) pour une cible. */
export function latestFor<T extends PublishedFile>(releases: readonly T[], target: InstallTarget): T | null {
  let best: T | null = null
  for (const r of releases) {
    if (r.retired_at || r.os_family !== target.os || r.arch !== target.arch || r.kind !== target.kind) continue
    if (!best || compareVersions(r.version, best.version) > 0) best = r
  }
  return best
}

// ---------------------------------------------------------------- téléphone Android (lot 13)

/** Schéma et version du contenu du QR code d'enrôlement lu par l'agent Android (ADR 0020). */
export const ANDROID_ENROLL_SCHEME = 'rmm-enroll:v1'

/** Empreinte SHA-256 normalisée : 64 caractères hexadécimaux minuscules, sans `:` ; `null` sinon. */
export function normalizeFingerprint(fingerprint: string | null | undefined): string | null {
  const hex = (fingerprint ?? '').trim().replace(/:/g, '').toLowerCase()
  return /^[0-9a-f]{64}$/.test(hex) ? hex : null
}

/**
 * Contenu du QR code d'enrôlement d'un téléphone Android (ADR 0020, « Enrôlement par QR code ») :
 * `rmm-enroll:v1?url=<URL wss de la passerelle, /agent compris>&fp=<SHA-256 du certificat, 64 hexa
 * minuscules>&token=<jeton d'enrôlement>`, chaque valeur encodée par `encodeURIComponent`. `null` si
 * le serveur n'a pas l'URL du plan agent ou l'empreinte, ou si le jeton est vide : jamais de QR code
 * trompeur. Le jeton n'apparaît que dans ce QR code, montré une seule fois (S11).
 */
export function buildAndroidEnrollmentUri(info: InstallInfo, token: string): string | null {
  const url = info.agent_url ? agentServerUrl(info.agent_url) : null
  const fp = normalizeFingerprint(info.server_cert_fingerprint)
  const secret = token.trim()
  if (!url || !fp || !secret) return null
  return `${ANDROID_ENROLL_SCHEME}?url=${encodeURIComponent(url)}&fp=${fp}&token=${encodeURIComponent(secret)}`
}

/** Dernière version Android active publiée (l'APK, quelle que soit l'architecture annoncée). */
export function latestAndroidApk<T extends PublishedFile>(releases: readonly T[]): T | null {
  let best: T | null = null
  for (const r of releases) {
    if (r.retired_at || (r.os_family as string) !== 'android' || r.kind !== 'binary') continue
    if (!best || compareVersions(r.version, best.version) > 0) best = r
  }
  return best
}

/** URL absolue du téléchargement de l'APK sans compte : `path` (`/api/v1/agent-downloads/…`) sur l'origine de l'API. */
export function apkDownloadUrl(apiBase: string, path: string): string | null {
  try {
    const url = new URL(path, apiBase)
    return url.protocol === 'https:' || url.protocol === 'http:' ? url.toString() : null
  } catch {
    return null
  }
}
