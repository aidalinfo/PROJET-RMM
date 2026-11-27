// Liste d'IP de l'organisation (S14, R11) : validation des CIDR et garde-fous de la console.
//
// La validation suit `parse_cidr` du serveur (crates/server-core/src/ip.rs) : adresse seule = /32 ou
// /128, bits d'hôte non nuls refusés (on ne corrige pas une faute de frappe en silence). La décision
// suit `evaluate_allowlist` : liste **vide = non restreinte**, liste dont toutes les entrées ont
// expiré = **fermée**. Le serveur reste seul juge ; ces fonctions servent à prévenir l'utilisateur
// avant qu'il ne se coupe lui-même de la console.
import ipaddr from 'ipaddr.js'

type Address = ipaddr.IPv4 | ipaddr.IPv6

export interface ParsedCidr {
  /** Forme normalisée, ex. `198.51.100.0/24`, `203.0.113.7/32`, `2001:db8::/32`. */
  cidr: string
  prefix: number
  /** `0.0.0.0/0` ou `::/0` : ouvre la console à tout Internet (R11). */
  catchAll: boolean
}

export type CidrError = 'empty' | 'syntax' | 'hostBits'

export type CidrResult = { ok: true; value: ParsedCidr } | { ok: false; error: CidrError }

function strictAddress(text: string): Address | null {
  if (text.includes('%')) return null
  if (text.includes(':')) return ipaddr.IPv6.isValid(text) ? ipaddr.IPv6.parse(text) : null
  return ipaddr.IPv4.isValidFourPartDecimal(text) ? ipaddr.IPv4.parse(text) : null
}

function canonical(addr: Address): Address {
  return addr.kind() === 'ipv6' && (addr as ipaddr.IPv6).isIPv4MappedAddress() ? (addr as ipaddr.IPv6).toIPv4Address() : addr
}

/** Adresse de réseau : les bits d'hôte (au-delà du préfixe) mis à zéro. */
function networkOf(addr: Address, prefix: number): Address {
  const bytes = addr.toByteArray().map((byte, i) => {
    const keep = Math.min(8, Math.max(0, prefix - i * 8))
    return keep === 0 ? 0 : byte & (0xff << (8 - keep)) & 0xff
  })
  return ipaddr.fromByteArray(bytes)
}

export function parseCidr(input: string): CidrResult {
  const text = input.trim()
  if (!text) return { ok: false, error: 'empty' }
  const slash = text.indexOf('/')
  if (slash < 0) {
    const addr = strictAddress(text)
    if (!addr) return { ok: false, error: 'syntax' }
    const ip = canonical(addr)
    const prefix = ip.kind() === 'ipv4' ? 32 : 128
    return { ok: true, value: { cidr: `${ip.toString()}/${prefix}`, prefix, catchAll: false } }
  }
  const addrText = text.slice(0, slash)
  const prefixText = text.slice(slash + 1)
  const addr = strictAddress(addrText)
  if (!addr || !/^\d{1,3}$/.test(prefixText)) return { ok: false, error: 'syntax' }
  const prefix = Number(prefixText)
  const max = addr.kind() === 'ipv4' ? 32 : 128
  if (prefix > max) return { ok: false, error: 'syntax' }
  const network = networkOf(addr, prefix)
  if (network.toString() !== addr.toString()) return { ok: false, error: 'hostBits' }
  return { ok: true, value: { cidr: `${network.toString()}/${prefix}`, prefix, catchAll: prefix === 0 } }
}

export function parseIp(text: string | null | undefined): Address | null {
  if (!text) return null
  const addr = strictAddress(text.trim())
  return addr ? canonical(addr) : null
}

/** L'adresse appartient-elle au CIDR (forme normalisée renvoyée par l'API) ? */
export function cidrContains(cidr: string, ip: Address): boolean {
  let range: [Address, number]
  try {
    range = ipaddr.parseCIDR(cidr)
  } catch {
    return false
  }
  const [net, bits] = range
  if (net.kind() !== ip.kind()) return false
  return ip.kind() === 'ipv4' ? (ip as ipaddr.IPv4).match(net as ipaddr.IPv4, bits) : (ip as ipaddr.IPv6).match(net as ipaddr.IPv6, bits)
}

export interface AllowEntry {
  id?: string
  cidr: string
  expires_at?: string | null
}

export type Access =
  | { kind: 'unrestricted' }
  | { kind: 'always' }
  | { kind: 'until'; at: Date }
  | { kind: 'denied' }
  | { kind: 'unknown' }

function isActive(entry: AllowEntry, now: Date): boolean {
  return !entry.expires_at || new Date(entry.expires_at).getTime() > now.getTime()
}

/** Accès de `clientIp` à la console avec cette liste : jamais restreint, permanent, jusqu'à une date, ou refusé. */
export function accessFor(entries: AllowEntry[], clientIp: string | null | undefined, now: Date): Access {
  if (entries.length === 0) return { kind: 'unrestricted' }
  const ip = parseIp(clientIp)
  if (!ip) return { kind: 'unknown' }
  const covering = entries.filter((e) => isActive(e, now) && cidrContains(e.cidr, ip))
  if (covering.length === 0) return { kind: 'denied' }
  if (covering.some((e) => !e.expires_at)) return { kind: 'always' }
  const last = Math.max(...covering.map((e) => new Date(e.expires_at as string).getTime()))
  return { kind: 'until', at: new Date(last) }
}

export interface ChangeAssessment {
  /** La modification ajoute `0.0.0.0/0` ou `::/0`. */
  catchAll: boolean
  /** Après la modification, l'IP courante est refusée : l'utilisateur se coupe de la console. */
  locksOut: boolean
  /** L'accès de l'IP courante prendra fin à cette date (plus tôt qu'avant). */
  shortensAccessTo: Date | null
  /** La liste devient vide : la console n'est plus restreinte par IP (R11). */
  liftsRestriction: boolean
}

export function assessChange(before: AllowEntry[], after: AllowEntry[], clientIp: string | null | undefined, now: Date, added?: ParsedCidr | null): ChangeAssessment {
  const a = accessFor(before, clientIp, now)
  const b = accessFor(after, clientIp, now)
  let shortensAccessTo: Date | null = null
  if (b.kind === 'until' && (a.kind === 'always' || a.kind === 'unrestricted' || (a.kind === 'until' && b.at < a.at))) {
    shortensAccessTo = b.at
  }
  return {
    catchAll: added?.catchAll ?? false,
    locksOut: b.kind === 'denied' && a.kind !== 'denied',
    shortensAccessTo,
    liftsRestriction: b.kind === 'unrestricted' && a.kind !== 'unrestricted',
  }
}

export function needsConfirmation(assessment: ChangeAssessment): boolean {
  return assessment.catchAll || assessment.locksOut || assessment.shortensAccessTo !== null || assessment.liftsRestriction
}
