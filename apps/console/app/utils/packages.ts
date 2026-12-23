// Écrans du lot 5 (paquets, déploiements, fenêtres de maintenance, correctifs Windows) : valeurs des
// énumérations du contrat, liens entre écrans, lecture des champs de formulaire et traduction des erreurs
// propres au dépôt de paquets. Aucune chaîne affichée ici : seulement des clés de traduction.
import type { Schemas } from '@rmm/api-client'

import { apiErrorCode, apiErrorKey } from '~/utils/api-errors'

export type PackageKind = Schemas['PackageKindDto']
export type Weekday = Schemas['WeekdayDto']
export type TargetStatus = Schemas['TargetStatusDto']
export type DeploymentStatus = Schemas['DeploymentStatusDto']
export type DeploymentKind = Schemas['DeploymentKindDto']
export type TargetCounts = Schemas['TargetCountsDto']

export const PACKAGE_KINDS: readonly PackageKind[] = ['msi', 'exe', 'winget', 'deb', 'rpm']
export const WEEKDAYS: readonly Weekday[] = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday']
export const TARGET_STATUSES: readonly TargetStatus[] = ['pending', 'running', 'succeeded', 'succeeded_reboot_required', 'failed', 'offline', 'cancelled', 'not_applicable']
export const DEPLOYMENT_STATUSES: readonly DeploymentStatus[] = ['scheduled', 'running', 'completed', 'cancelled']
export const DEPLOYMENT_KINDS: readonly DeploymentKind[] = ['package', 'windows_updates']
/** Entrées du journal d'exécution (`DeploymentEventDto.kind`). */
export const DEPLOYMENT_EVENT_KINDS = ['created', 'dispatched', 'send_failed', 'succeeded', 'failed', 'failed_retry', 'expired', 'retried', 'cancelled', 'stop_requested', 'stop_unsupported', 'stop_too_late', 'completed', 'window_deleted'] as const
/** Entrée inscrite quand la fenêtre de maintenance du déploiement est supprimée
 *  (`WINDOW_DELETED_EVENT`, crates/server-core/src/repo/maintenance.rs) : le serveur refuse ensuite
 *  sa relance (409). */
export const WINDOW_DELETED_EVENT = 'window_deleted' satisfies (typeof DEPLOYMENT_EVENT_KINDS)[number]
/** Étapes rapportées par l'agent (`DeploymentTargetDto.stage`). */
export const TARGET_STAGES = ['downloading', 'verifying', 'installing'] as const

/** Bornes du contrat (`NewDeploymentDto`, `NewMaintenanceWindowDto`, `NewPackageVersionDto`). */
export const LIMITS = {
  concurrency: { min: 1, max: 1000, default: 10 },
  attempts: { min: 1, max: 10, default: 1 },
  duration: { min: 1, max: 1440 },
  timeout: { min: 1, max: 86_400, default: 3600 },
} as const

/** Le type de paquet demande-t-il un fichier déposé sur le serveur ? */
export const needsFile = (kind: PackageKind): boolean => kind !== 'winget'

/** Extension du fichier attendu pour un type de paquet à fichier. */
export const fileExtension = (kind: PackageKind): string => (kind === 'winget' ? '' : `.${kind}`)

// ------------------------------------------------------------------ cohérence du système (lot 9)
// Même règle que le serveur (`crates/server-core/src/repo/deployments.rs`, `incompatibility`) : le
// serveur refuse une machine désignée incompatible et marque « non applicable » celle d'un groupe ; la
// console ne propose que les machines compatibles.

export type TargetOs = Schemas['OsFamilyDto']
/** Contenu d'un déploiement : un type de paquet, ou `null` pour des correctifs Windows. */
export type DeployedContent = PackageKind | null
/** Système exigé par un contenu : famille, et famille de paquets de la distribution pour Linux. */
export type Requirement = 'windows' | 'deb' | 'rpm'

export function requirementOf(content: DeployedContent): Requirement {
  return content === 'deb' || content === 'rpm' ? content : 'windows'
}

/** Système des machines qui savent installer ce contenu. */
export const requiredOs = (content: DeployedContent): TargetOs => (requirementOf(content) === 'windows' ? 'windows' : 'linux')

/** Famille de paquets d'une distribution Linux, d'après son nom (`NAME` de `os-release`) ; `null` si
 *  elle n'est pas l'une des distributions supportées par l'agent Linux. */
export function linuxPackageFamily(osName: string | null | undefined): 'deb' | 'rpm' | null {
  const name = (osName ?? '').toLowerCase()
  if (name.includes('debian') || name.includes('ubuntu')) return 'deb'
  if (name.includes('rocky') || name.includes('almalinux') || name.includes('fedora')) return 'rpm'
  return null
}

/** La machine peut-elle recevoir ce contenu ? Un système inconnu (inventaire pas encore reçu) n'est pas
 *  écarté : le serveur ne le refuse pas non plus. */
export function isCompatible(content: DeployedContent, machine: { os_family?: TargetOs | null; os_name?: string | null }): boolean {
  if (!machine.os_family) return true
  if (machine.os_family !== requiredOs(content)) return false
  if (content !== 'deb' && content !== 'rpm') return true
  const family = linuxPackageFamily(machine.os_name)
  return family === null || family === content
}

/** Un déploiement encore actif (annulable). */
export const isActiveDeployment = (status: DeploymentStatus): boolean => status === 'scheduled' || status === 'running'

/** Machines qu'une relance ferait repartir (lot 5 critère 2) : en échec ou hors ligne, rien d'autre (ni les
 *  machines « non applicables », dont le système ne convient pas). */
export const retryableCount = (counts: TargetCounts): number => counts.failed + counts.offline

/** Machines traitées (succès, avec ou sans redémarrage requis) : jamais réinstallées par une relance. */
export const succeededCount = (counts: TargetCounts): number => counts.succeeded + counts.succeeded_reboot_required

/** La fenêtre de maintenance du déploiement a-t-elle été supprimée (d'après son journal) ? */
export const windowDeleted = (events: readonly { kind: string }[]): boolean => events.some((e) => e.kind === WINDOW_DELETED_EVENT)

/** Message d'un refus de relance. Le serveur (`retry_deployment`, crates/server-core/src/repo/deployments.rs)
 *  répond 409 pour un déploiement annulé ou dont la fenêtre a été supprimée : chacun a son message ;
 *  toute autre erreur suit la traduction commune des erreurs de l'API. */
export function retryErrorKey(error: unknown, deployment: { status: DeploymentStatus; windowDeleted: boolean }): string {
  if (apiErrorCode(error) === 'conflict') {
    if (deployment.windowDeleted) return 'deployments.retry.windowDeleted'
    if (deployment.status === 'cancelled') return 'deployments.retry.conflict'
  }
  return apiErrorKey(error)
}

/** Capacité qui pilote (relance, annulation) un déploiement de ce type. */
export const deploymentCapability = (kind: DeploymentKind): Schemas['CapabilityDto'] => (kind === 'package' ? 'manage_packages' : 'install_patches')

/** Lien vers la création d'un déploiement : sélection d'appareils, type, version de paquet. */
export function deploymentLink(machineIds: string[], options: { kind?: DeploymentKind; versionId?: string } = {}): string {
  const query = new URLSearchParams()
  if (machineIds.length) query.set('machines', machineIds.join(','))
  if (options.kind === 'windows_updates') query.set('kind', 'updates')
  if (options.versionId) query.set('version', options.versionId)
  const qs = query.toString()
  return qs ? `/deployments/new?${qs}` : '/deployments/new'
}

/** Arguments d'installation : un par ligne (pas d'interprétation des guillemets, rien n'est deviné). */
export function parseArgs(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
}

/** Codes de retour tenus pour un succès, séparés par des virgules ou des espaces ; `null` si invalide. */
export function parseExitCodes(text: string): number[] | null {
  const parts = text.split(/[\s,;]+/).filter((p) => p.length > 0)
  const codes: number[] = []
  for (const p of parts) {
    if (!/^-?\d+$/.test(p)) return null
    const n = Number(p)
    if (!Number.isSafeInteger(n) || n < -2_147_483_648 || n > 2_147_483_647) return null
    codes.push(n)
  }
  return [...new Set(codes)]
}

/** Heure locale `HH:MM` (24 h). */
export const isHourMinute = (value: string): boolean => /^([01]\d|2[0-3]):[0-5]\d$/.test(value)

/** Entier compris entre deux bornes. */
export const inRange = (value: unknown, min: number, max: number): boolean => typeof value === 'number' && Number.isInteger(value) && value >= min && value <= max

/** Un seul argument de winget : sans blanc, guillemet ni tiret initial (il deviendrait une option). */
const isWingetToken = (value: string): boolean => /^[^\s"-][^\s"]*$/.test(value)

/** Identifiant winget exact. Source `winget` (vide ou `winget`) : `Éditeur.Produit`, sans espace.
 *  Autre source (ex. `msstore`, dont les identifiants n'ont pas de point : `9NBLGGH4NNS1`) : un seul
 *  argument, comme le serveur et l'agent l'acceptent. */
export const isWingetId = (value: string, source = ''): boolean => {
  const id = value.trim()
  const src = source.trim().toLowerCase()
  if (src === '' || src === 'winget') return /^[A-Za-z0-9][A-Za-z0-9._+-]*\.[A-Za-z0-9._+-]+$/.test(id)
  return id.length <= 200 && isWingetToken(id)
}

/** Source winget facultative (`--source`) : vide, ou un seul mot sans tiret initial (ex. `msstore`). */
export const isWingetSource = (value: string): boolean => {
  const source = value.trim()
  return source === '' || (source.length <= 100 && isWingetToken(source))
}

const FALLBACK_ZONES = ['UTC', 'Europe/Paris', 'Europe/Brussels', 'Europe/Zurich', 'Europe/Luxembourg', 'Europe/London', 'America/Montreal', 'America/New_York', 'Indian/Reunion', 'America/Martinique', 'Pacific/Noumea']

/** Fuseaux horaires IANA proposés (ceux du navigateur, sinon une liste courte), `UTC` compris. */
export function timeZones(): string[] {
  const intl = Intl as unknown as { supportedValuesOf?: (key: string) => string[] }
  let zones: string[] = []
  try {
    zones = intl.supportedValuesOf?.('timeZone') ?? []
  } catch {
    // Navigateur ancien : la liste courte suffit, le fuseau reste saisi explicitement.
    zones = []
  }
  const list = zones.length ? [...zones] : [...FALLBACK_ZONES]
  if (!list.includes('UTC')) list.unshift('UTC')
  return list
}

/** Fuseau du navigateur (valeur proposée par défaut, jamais imposée). */
export function browserTimeZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'
  } catch {
    return 'UTC'
  }
}

/** Valeur d'un champ `datetime-local` (heure du navigateur) en RFC 3339 ; `null` si vide ou invalide. */
export function localInputToIso(value: string): string | null {
  if (!value) return null
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? null : date.toISOString()
}

/** Erreur du dépôt de fichier : statut HTTP et code stable → clé de traduction. */
export function uploadErrorKey(status: number, code: string | undefined): string {
  if (status === 413 || code === 'too_large') return 'packages.upload.errors.tooLarge'
  if (code === 'quota_exceeded') return 'packages.upload.errors.quota'
  if (code === 'upload_in_progress' || code === 'uploads_busy') return 'packages.upload.errors.busy'
  if (code === 'upload_timeout') return 'packages.upload.errors.network'
  if (status === 409) return 'packages.upload.errors.alreadyUploaded'
  if (code === 'repository_unavailable' || status === 503) return 'packages.upload.errors.unavailable'
  if (status === 400) return 'packages.upload.errors.invalid'
  if (status === 0) return 'packages.upload.errors.network'
  return apiErrorKey(code ? { code } : null)
}

/** Retrait d'un paquet, d'une version, ou suppression d'une fenêtre : `409` = un déploiement actif s'y rattache. */
export function inUseErrorKey(error: unknown, inUseKey: string): string {
  const code = (error as { code?: unknown } | null | undefined)?.code
  return code === 'conflict' ? inUseKey : apiErrorKey(error)
}

/** Erreur du rafraîchissement des correctifs (la machine est interrogée, jusqu'à 5 minutes). */
export function refreshErrorKey(error: unknown): string {
  const code = (error as { code?: unknown } | null | undefined)?.code
  if (code === 'agent_error') return 'updates.errors.agent'
  // Délai dépassé (la recherche continue peut-être, son relevé sera enregistré) ou ordre jamais parti,
  // file de l'agent pleine : l'API ne distingue pas les deux, le texte non plus (#337).
  if (code === 'agent_timeout') return 'updates.errors.timeout'
  return apiErrorKey(error)
}

/** Code Windows (HRESULT) d'un échec rapporté par l'agent, ex. `0x80240438` ; `null` s'il n'en porte pas
 *  (`0x00000000` : erreur sans code système). Le texte de l'agent, en français, n'est pas affiché. */
export function windowsErrorCode(error: unknown): string | null {
  const { code, message } = (error ?? {}) as { code?: unknown; message?: unknown }
  if (code !== 'agent_error' || typeof message !== 'string') return null
  const hex = /\bcode 0x([0-9a-f]{8})\b/i.exec(message)?.[1]
  return hex && !/^0+$/.test(hex) ? `0x${hex.toUpperCase()}` : null
}

/** Saisie d'une version (création de paquet, « Ajouter une version »). */
export interface VersionDraft {
  kind: PackageKind
  version: string
  /** Arguments de l'installeur, un par ligne. */
  args: string
  wingetId: string
  wingetVersion: string
  /** Source winget ; vide : `winget`, le dépôt communautaire (ADR 0005), `msstore` pour le Microsoft Store. */
  wingetSource: string
  /** Codes de succès ; vide : 0 et 3010 (valeur du serveur). */
  exitCodes: string
  timeoutSecs: number
}

export function emptyVersionDraft(kind: PackageKind = 'msi'): VersionDraft {
  return { kind, version: '', args: '', wingetId: '', wingetVersion: '', wingetSource: '', exitCodes: '', timeoutSecs: LIMITS.timeout.default }
}

export type VersionProblem = 'version' | 'args' | 'wingetId' | 'wingetSource' | 'exitCodes' | 'timeout'

/** Champs à corriger avant l'envoi. Un EXE doit recevoir ses arguments silencieux : l'agent tourne en
 *  SYSTEM, sans personne pour répondre à un assistant d'installation. Un `.deb` ou un `.rpm` s'installe
 *  en mode non interactif (`apt-get install -y`, `dnf install -y`) : options facultatives. */
export function versionProblems(draft: VersionDraft): VersionProblem[] {
  const problems: VersionProblem[] = []
  if (!draft.version.trim()) problems.push('version')
  if (draft.kind === 'exe' && parseArgs(draft.args).length === 0) problems.push('args')
  if (draft.kind === 'winget' && !isWingetId(draft.wingetId, draft.wingetSource)) problems.push('wingetId')
  if (draft.kind === 'winget' && !isWingetSource(draft.wingetSource)) problems.push('wingetSource')
  if (parseExitCodes(draft.exitCodes) === null) problems.push('exitCodes')
  if (!inRange(draft.timeoutSecs, LIMITS.timeout.min, LIMITS.timeout.max)) problems.push('timeout')
  return problems
}

/** Les arguments d'un EXE reprennent-ils l'installeur ? L'agent lance déjà le fichier déposé : un nom de
 *  fichier en argument rend souvent l'installeur interactif, donc bloqué sans personne pour répondre
 *  (#339). Simple avertissement : un argument peut citer un autre exécutable à bon droit. Nom du fichier
 *  inconnu (pas encore déposé) : seul un argument qui commence par un chemin en `.exe` est signalé. */
export function argsRepeatInstaller(draft: Pick<VersionDraft, 'kind' | 'args'>, fileName?: string | null): boolean {
  if (draft.kind !== 'exe') return false
  const name = fileName?.trim().toLowerCase()
  return parseArgs(draft.args).some((raw) => {
    const arg = raw.toLowerCase().replaceAll('"', '').trim()
    return (!!name && arg.includes(name)) || /^[^/=-][^=]*\.exe(\s|$)/.test(arg)
  })
}

/** Corps de `POST /packages/{id}/versions` (saisie supposée valide). */
export function versionBody(draft: VersionDraft): Schemas['NewPackageVersionDto'] {
  const body: Schemas['NewPackageVersionDto'] = {
    kind: draft.kind,
    version: draft.version.trim(),
    success_exit_codes: parseExitCodes(draft.exitCodes) ?? [],
    timeout_secs: draft.timeoutSecs,
  }
  if (draft.kind === 'winget') {
    body.winget_id = draft.wingetId.trim()
    if (draft.wingetVersion.trim()) body.winget_version = draft.wingetVersion.trim()
    if (draft.wingetSource.trim()) body.winget_source = draft.wingetSource.trim()
  } else {
    body.install_args = parseArgs(draft.args)
  }
  return body
}

/** Saisie préremplie d'une version existante (correction). */
export function draftFromVersion(version: Schemas['PackageVersionDto']): VersionDraft {
  return {
    kind: version.kind,
    version: version.version,
    args: version.install_args.join('\n'),
    wingetId: version.winget_id ?? '',
    wingetVersion: version.winget_version ?? '',
    wingetSource: version.winget_source ?? '',
    exitCodes: version.success_exit_codes.join(', '),
    timeoutSecs: version.timeout_secs,
  }
}

/** Corps de `PUT /package-versions/{id}` (saisie supposée valide) : tous les champs, sans le type. */
export function versionUpdateBody(draft: VersionDraft): Schemas['PackageVersionUpdateDto'] {
  const body = versionBody(draft)
  return {
    version: body.version,
    install_args: body.install_args,
    success_exit_codes: body.success_exit_codes,
    timeout_secs: body.timeout_secs,
    winget_id: body.winget_id,
    winget_version: body.winget_version,
    winget_source: body.winget_source,
  }
}

/** Heure de fermeture d'une fenêtre (`HH:MM`, peut passer minuit) et nombre de jours franchis. */
export function windowEnd(start: string, durationMinutes: number): { time: string; nextDay: boolean } {
  const [h, m] = start.split(':').map(Number)
  const total = (h ?? 0) * 60 + (m ?? 0) + durationMinutes
  const wrapped = ((total % 1440) + 1440) % 1440
  const hh = String(Math.floor(wrapped / 60)).padStart(2, '0')
  const mm = String(wrapped % 60).padStart(2, '0')
  return { time: `${hh}:${mm}`, nextDay: total >= 1440 }
}

/** Date et heure d'un instant, lues dans un fuseau donné (celui de la fenêtre), fuseau affiché. */
export function formatInZone(value: string | null | undefined, timeZone: string, locale: string): string {
  if (!value) return ''
  try {
    return new Intl.DateTimeFormat(locale === 'en' ? 'en-GB' : 'fr-FR', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit', timeZone, timeZoneName: 'short' }).format(new Date(value))
  } catch {
    return new Date(value).toISOString()
  }
}
