// Filtrage par IP source du plan opérateur, côté application (CDC S14, §7.6, annexe C.7).
//
// Règle centrale : l'en-tête `X-Forwarded-For` n'est lu QUE si la connexion vient d'un proxy déclaré de
// confiance (`RMM_TRUSTED_PROXIES`). L'adresse du client est alors la première adresse non fiable en
// partant de la droite de l'en-tête. Sans proxy de confiance, seule compte l'adresse de la socket : un
// en-tête forgé par l'appelant n'a aucun effet.

import { isIP, isIPv4 } from 'node:net'

import ipaddr from 'ipaddr.js'

export type Cidr = [ipaddr.IPv4 | ipaddr.IPv6, number]

export class CidrError extends Error {
  override name = 'CidrError'
}

/** Normalise une adresse (IPv4 projetée en IPv6 → IPv4). `null` si ce n'est pas une adresse IP. */
export function parseIp(value: string): ipaddr.IPv4 | ipaddr.IPv6 | null {
  const trimmed = value.trim().replace(/^\[(.*)\]$/, '$1')
  if (!ipaddr.isValid(trimmed)) return null
  const addr = ipaddr.parse(trimmed)
  if (addr.kind() === 'ipv6' && (addr as ipaddr.IPv6).isIPv4MappedAddress()) {
    return (addr as ipaddr.IPv6).toIPv4Address()
  }
  return addr
}

/** Lit une plage CIDR (une adresse seule vaut /32 ou /128). Lève `CidrError` si elle est invalide. */
export function parseCidr(value: string): Cidr {
  const trimmed = value.trim()
  if (!trimmed.includes('/')) {
    const addr = parseIp(trimmed)
    if (!addr) throw new CidrError(`plage CIDR invalide : « ${trimmed} »`)
    return [addr, addr.kind() === 'ipv4' ? 32 : 128]
  }
  try {
    const [addr, bits] = ipaddr.parseCIDR(trimmed)
    if (addr.kind() === 'ipv6' && (addr as ipaddr.IPv6).isIPv4MappedAddress() && bits >= 96) {
      return [(addr as ipaddr.IPv6).toIPv4Address(), bits - 96]
    }
    return [addr, bits]
  } catch {
    throw new CidrError(`plage CIDR invalide : « ${trimmed} »`)
  }
}

/** Liste séparée par des virgules ou des espaces ; vide → liste vide. */
export function parseCidrList(value: string | undefined): Cidr[] {
  if (!value) return []
  return value
    .split(/[\s,]+/)
    .filter(Boolean)
    .map(parseCidr)
}

export function inCidrs(ip: ipaddr.IPv4 | ipaddr.IPv6, cidrs: readonly Cidr[]): boolean {
  return cidrs.some(([range, bits]) => range.kind() === ip.kind() && ip.match(range, bits))
}

/** `X-Forwarded-For` illisible venant d'un proxy de confiance : la requête est rejetée (400). */
export class MalformedForwardedForError extends Error {
  override name = 'MalformedForwardedForError'
}

function canonical(addr: ipaddr.IPv4 | ipaddr.IPv6): ipaddr.IPv4 | ipaddr.IPv6 {
  if (addr.kind() === 'ipv6' && (addr as ipaddr.IPv6).isIPv4MappedAddress()) return (addr as ipaddr.IPv6).toIPv4Address()
  return addr
}

/**
 * Adresse IP écrite strictement (IPv4 en quatre nombres décimaux, IPv6 sans zone), comme
 * `IpAddr::from_str` côté Rust : `ipaddr.isValid` accepterait `127.1` ou `0x7f.0.0.1`.
 */
function strictIp(text: string): ipaddr.IPv4 | ipaddr.IPv6 | null {
  if (text.includes('%') || isIP(text) === 0) return null
  return canonical(ipaddr.parse(text))
}

function isPortSuffix(text: string): boolean {
  return /^:[0-9]{1,5}$/.test(text)
}

/**
 * Un saut de `X-Forwarded-For` : adresse seule, `[v6]`, `[v6]:port` ou `v4:port`. Même règle que
 * `parse_hop` (crates/server-core/src/ip.rs) ; toute autre forme lève `MalformedForwardedForError`.
 */
export function parseHop(hop: string): ipaddr.IPv4 | ipaddr.IPv6 {
  const text = hop.trim()
  const direct = strictIp(text)
  if (direct) return direct
  if (text.startsWith('[')) {
    const close = text.indexOf(']')
    if (close < 0) throw new MalformedForwardedForError('saut X-Forwarded-For illisible')
    const after = text.slice(close + 1)
    if (!(after === '' || isPortSuffix(after))) throw new MalformedForwardedForError('saut X-Forwarded-For illisible')
    const inside = strictIp(text.slice(1, close))
    if (!inside) throw new MalformedForwardedForError('saut X-Forwarded-For illisible')
    return inside
  }
  const colon = text.indexOf(':')
  if (colon >= 0) {
    const addr = text.slice(0, colon)
    if (isPortSuffix(text.slice(colon)) && isIPv4(addr)) return ipaddr.parse(addr)
  }
  throw new MalformedForwardedForError('saut X-Forwarded-For illisible')
}

/**
 * Adresse du client. `remoteAddress` est l'adresse de la socket (le seul fait non falsifiable) ;
 * `forwardedFor` la valeur brute de `X-Forwarded-For` (plusieurs en-têtes déjà joints par des virgules).
 * Même algorithme que `client_ip` côté Rust : un saut illisible dans la partie lue lève
 * `MalformedForwardedForError` (jamais de repli sur l'adresse du proxy).
 */
export function resolveClientIp(
  remoteAddress: string | undefined,
  forwardedFor: string | undefined,
  trustedProxies: readonly Cidr[],
): ipaddr.IPv4 | ipaddr.IPv6 | null {
  const remote = remoteAddress ? parseIp(remoteAddress) : null
  if (!remote) return null
  if (!inCidrs(remote, trustedProxies) || forwardedFor === undefined || forwardedFor.trim() === '') return remote
  const hops = forwardedFor.split(',')
  let candidate: ipaddr.IPv4 | ipaddr.IPv6 = remote
  for (let i = hops.length - 1; i >= 0; i--) {
    const hop = parseHop(hops[i] ?? '')
    candidate = hop
    if (!inCidrs(hop, trustedProxies)) return hop
  }
  return candidate
}

/**
 * Chemin de la requête tel qu'un routeur pourrait le comprendre : décodé, `//` fusionnés, `.` et `..`
 * résolus, sans la requête. `null` si le décodage échoue (le chemin est alors traité comme sensible).
 */
export function normalizeRequestPath(rawPath: string): string | null {
  const path = rawPath.split('?')[0] ?? ''
  let decoded = path
  try {
    // Deux passes au plus : un double encodage (`%252e`) ne doit pas masquer un `..`.
    for (let i = 0; i < 2 && /%[0-9a-f]{2}/i.test(decoded); i++) decoded = decodeURIComponent(decoded)
  } catch {
    return null
  }
  if (/%[0-9a-f]{2}/i.test(decoded)) return null
  const segments: string[] = []
  for (const segment of decoded.replace(/\\/g, '/').split('/')) {
    if (segment === '' || segment === '.') continue
    if (segment === '..') segments.pop()
    else segments.push(segment)
  }
  return `/${segments.join('/')}`
}

/**
 * Segments suivis d'un secret dans le chemin : jeton de réinitialisation, identifiant d'invitation (page
 * et route `/api/console/invitations/<id>`), liens à capacité de la page de téléchargement Android
 * (`/d/<id>`, `/api/v1/download-pages/<id>`, `/api/v1/agent-downloads/rmm_apk_…`). La requête (`?k=`,
 * clé d'invitation) n'est jamais écrite.
 */
const SECRET_FOLLOWS = new Set(['reset-password', 'invitation', 'invitations', 'd', 'download-pages', 'agent-downloads'])

function safeDecode(segment: string): string {
  try {
    return decodeURIComponent(segment)
  } catch {
    return segment
  }
}

/**
 * Chemin à journaliser : sans chaîne de requête ni fragment (`?token=…` de la réinitialisation et de
 * la vérification d'adresse), et le segment qui suit `/reset-password/` ou `/invitation/` remplacé par
 * `REDACTED` (même encodé ou en majuscules). Même règle que le filtre du journal d'accès de Caddy.
 */
export function pathForLog(rawPath: string): string {
  const path = rawPath.split(/[?#]/, 1)[0] ?? ''
  const segments = path.split('/')
  for (let i = 1; i < segments.length; i++) {
    if (segments[i] !== '' && SECRET_FOLLOWS.has(safeDecode(segments[i - 1] ?? '').toLowerCase())) segments[i] = 'REDACTED'
  }
  return segments.join('/')
}

/**
 * La liste d'IP de l'organisation s'applique-t-elle à ce chemin ? Oui pour toute l'API (`/api/…`,
 * reconnue après normalisation et sans tenir compte de la casse) sauf les chemins exacts de `exempt`.
 * Un chemin indécodable est traité comme de l'API (échec fermé).
 */
export function organizationCheckApplies(rawPath: string, exempt: ReadonlySet<string>): boolean {
  const raw = rawPath.split('?')[0] ?? ''
  const normalized = normalizeRequestPath(rawPath)
  if (normalized === null) return true
  const isApi = normalized.toLowerCase().startsWith('/api/') || raw.toLowerCase().startsWith('/api/')
  if (!isApi) return false
  // Exemption sur le chemin EXACT seulement : `/api/auth/get-session/../../console/x` n'est pas exempté.
  return !(raw === normalized && exempt.has(raw))
}

export interface IpFilterDecision {
  allowed: boolean
  clientIp: string | null
  reason: 'unrestricted' | 'listed' | 'not-listed' | 'unknown-address' | 'all-expired'
}

/** Applique une liste d'autorisation ; une liste vide ne restreint pas. */
export function decide(clientIp: ipaddr.IPv4 | ipaddr.IPv6 | null, allowed: readonly Cidr[]): IpFilterDecision {
  const text = clientIp ? clientIp.toString() : null
  if (allowed.length === 0) return { allowed: true, clientIp: text, reason: 'unrestricted' }
  if (!clientIp) return { allowed: false, clientIp: null, reason: 'unknown-address' }
  return inCidrs(clientIp, allowed)
    ? { allowed: true, clientIp: text, reason: 'listed' }
    : { allowed: false, clientIp: text, reason: 'not-listed' }
}

/**
 * Applique la liste d'une organisation (`OrgIpAllowlist.allowedCidrs`) : `null` = aucune entrée, non
 * restreinte ; `[]` = toutes les entrées ont expiré, refus (règle de `evaluate_allowlist`).
 */
export function decideOrganization(clientIp: ipaddr.IPv4 | ipaddr.IPv6 | null, cidrs: readonly string[] | null): IpFilterDecision {
  const text = clientIp ? clientIp.toString() : null
  if (cidrs === null) return { allowed: true, clientIp: text, reason: 'unrestricted' }
  if (cidrs.length === 0) return { allowed: false, clientIp: text, reason: 'all-expired' }
  return decide(clientIp, parseCidrList(cidrs.join(',')))
}

/**
 * Listes d'IP par organisation (lot 1 : « gestion des listes d'IP par organisation »). Elles vivent dans
 * le schéma `rmm` des services Rust ; tant que la table n'existe pas, `noOrgIpAllowlist` ne restreint
 * rien. `null` = organisation sans liste (non restreinte) ; `[]` = liste dont toutes les entrées ont
 * expiré : console FERMÉE pour l'organisation (même règle que `evaluate_allowlist` côté Rust).
 */
export interface OrgIpAllowlist {
  readonly enabled: boolean
  allowedCidrs(organizationId: string): Promise<string[] | null>
}

export const noOrgIpAllowlist: OrgIpAllowlist = {
  enabled: false,
  async allowedCidrs() {
    return null
  },
}

export interface IpFilterConfig {
  trustedProxies: Cidr[]
  allowed: Cidr[]
}

export function loadIpFilterConfig(env: Record<string, string | undefined> = process.env): IpFilterConfig {
  return {
    trustedProxies: parseCidrList(env.RMM_TRUSTED_PROXIES),
    allowed: parseCidrList(env.RMM_CONSOLE_ALLOWED_CIDRS),
  }
}
