// Filtrage par IP source du plan opérateur, côté application (CDC S14, §7.6, annexe C.7).
//
// Règle centrale : l'en-tête `X-Forwarded-For` n'est lu QUE si la connexion vient d'un proxy déclaré de
// confiance (`RMM_TRUSTED_PROXIES`). L'adresse du client est alors la première adresse non fiable en
// partant de la droite de l'en-tête. Sans proxy de confiance, seule compte l'adresse de la socket : un
// en-tête forgé par l'appelant n'a aucun effet.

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

/**
 * Adresse du client. `remoteAddress` est l'adresse de la socket (le seul fait non falsifiable) ;
 * `forwardedFor` la valeur brute de `X-Forwarded-For` (plusieurs en-têtes déjà joints par des virgules).
 */
export function resolveClientIp(
  remoteAddress: string | undefined,
  forwardedFor: string | undefined,
  trustedProxies: readonly Cidr[],
): ipaddr.IPv4 | ipaddr.IPv6 | null {
  const remote = remoteAddress ? parseIp(remoteAddress) : null
  if (!remote) return null
  if (!inCidrs(remote, trustedProxies) || !forwardedFor) return remote
  const hops = forwardedFor.split(',').map((h) => h.trim()).filter(Boolean)
  let candidate: ipaddr.IPv4 | ipaddr.IPv6 = remote
  for (let i = hops.length - 1; i >= 0; i--) {
    const hop = parseIp(hops[i] ?? '')
    // Une valeur illisible dans la chaîne de confiance : on s'arrête au dernier saut sûr.
    if (!hop) return candidate
    candidate = hop
    if (!inCidrs(hop, trustedProxies)) return hop
  }
  return candidate
}

export interface IpFilterDecision {
  allowed: boolean
  clientIp: string | null
  reason: 'unrestricted' | 'listed' | 'not-listed' | 'unknown-address'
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
 * Listes d'IP par organisation (lot 1 : « gestion des listes d'IP par organisation »). Elles vivent dans
 * le schéma `rmm` des services Rust ; tant que la table n'existe pas, `noOrgIpAllowlist` ne restreint
 * rien. `null` = organisation sans liste (non restreinte).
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
