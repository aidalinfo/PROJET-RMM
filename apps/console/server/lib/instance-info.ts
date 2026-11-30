// Ce que la console sait de l'instance, en complément de `GET /api/v1/instance/status` (rmm-server) pour
// l'écran « Serveur » (lot 11, maquette §3.9) : version et processus de la console, comptes et
// organisations (tables de Better Auth, que rmm-server ne lit pas), et certificat TLS public de la console
// (Caddy, ACME), le seul qui expire vraiment : rmm-server ne le voit pas.
//
// Réservé à l'administrateur de l'instance (rôle global `admin`) : agrégats seulement, sans nom ni
// identifiant. Ce n'est pas de la supervision (N1) : une photographie à la demande.

import { connect, type PeerCertificate } from 'node:tls'

import { createError, defineEventHandler, getRequestHeaders } from 'h3'
import type { Pool } from 'pg'

import { isInstanceAdmin } from '../../shared/access'
import type { Auth } from './auth'

export interface AccountCounts {
  users: number
  instanceAdmins: number
  twoFactorUsers: number
  bannedUsers: number
  organizations: number
  activeSessions: number
  signInsLast24h: number
}

export type TlsProbeError = 'not_https' | 'unreachable'

export interface TlsCertificateInfo {
  host: string
  /** Échéance (ISO 8601), ou `null` si le certificat n'a pas pu être lu (`error`). */
  validTo: string | null
  validFrom: string | null
  issuer: string | null
  /** La chaîne est-elle reconnue par les autorités de confiance de Node ? */
  trusted: boolean | null
  error: TlsProbeError | null
}

export interface ConsoleInstanceInfo {
  console: {
    version: string
    node: string
    uptimeSeconds: number
    production: boolean
    smtpConfigured: boolean
    billingConfigured: boolean
    mcpEnabled: boolean
  }
  accounts: AccountCounts
  tls: TlsCertificateInfo
}

/** Comptes et organisations de l'instance (agrégats). */
export async function readAccountCounts(pool: Pool): Promise<AccountCounts> {
  const res = await pool.query<Record<keyof AccountCounts, string>>(
    `select (select count(*) from "user") as "users",
            (select count(*) from "user" u where 'admin' = any(string_to_array(replace(coalesce(u."role", ''), ' ', ''), ','))) as "instanceAdmins",
            (select count(*) from "user" where "twoFactorEnabled" is true) as "twoFactorUsers",
            (select count(*) from "user" where "banned" is true) as "bannedUsers",
            (select count(*) from "organization") as "organizations",
            (select count(*) from "session" where "expiresAt" > now()) as "activeSessions",
            (select count(*) from "session" where "createdAt" > now() - interval '24 hours') as "signInsLast24h"`,
  )
  const row = res.rows[0]
  const n = (key: keyof AccountCounts) => Number(row?.[key] ?? 0)
  return {
    users: n('users'),
    instanceAdmins: n('instanceAdmins'),
    twoFactorUsers: n('twoFactorUsers'),
    bannedUsers: n('bannedUsers'),
    organizations: n('organizations'),
    activeSessions: n('activeSessions'),
    signInsLast24h: n('signInsLast24h'),
  }
}

/** Date d'un champ `valid_to`/`valid_from` de Node (« Mar  1 12:00:00 2027 GMT ») en ISO 8601. */
export function certificateDate(value: string | undefined): string | null {
  if (!value) return null
  const time = Date.parse(value)
  return Number.isNaN(time) ? null : new Date(time).toISOString()
}

/** Émetteur lisible : organisation, puis nom commun. */
export function issuerName(cert: Pick<PeerCertificate, 'issuer'>): string | null {
  const issuer = cert.issuer as Record<string, string | string[] | undefined> | undefined
  const first = (v: string | string[] | undefined) => (Array.isArray(v) ? v[0] : v)
  const parts = [first(issuer?.O), first(issuer?.CN)].filter((p): p is string => !!p)
  return parts.length ? parts.join(' — ') : null
}

/**
 * Lit le certificat présenté pour `baseUrl` (SNI = son nom d'hôte). `probe` (`hôte:port`) redirige la
 * connexion, par exemple vers `caddy:443` dans la pile compose, où le nom public de la console ne se
 * résout pas forcément depuis le conteneur. Rien n'est envoyé après la poignée de main.
 */
export function probeTlsCertificate(baseUrl: string, probe: string | null, timeoutMs = 3000): Promise<TlsCertificateInfo> {
  const url = new URL(baseUrl)
  const host = url.hostname
  const empty = (error: TlsProbeError): TlsCertificateInfo => ({ host, validTo: null, validFrom: null, issuer: null, trusted: null, error })
  if (url.protocol !== 'https:') return Promise.resolve(empty('not_https'))
  let target = { host, port: Number(url.port || 443) }
  if (probe) {
    const at = probe.lastIndexOf(':')
    const port = Number(probe.slice(at + 1))
    if (at > 0 && Number.isInteger(port) && port > 0 && port < 65536) target = { host: probe.slice(0, at), port }
  }
  return new Promise((resolve) => {
    const socket = connect({ host: target.host, port: target.port, servername: host, rejectUnauthorized: false, timeout: timeoutMs })
    let settled = false
    const done = (info: TlsCertificateInfo) => {
      if (settled) return
      settled = true
      socket.destroy()
      resolve(info)
    }
    socket.once('secureConnect', () => {
      const cert = socket.getPeerCertificate()
      if (!cert || !cert.valid_to) return done(empty('unreachable'))
      done({ host, validTo: certificateDate(cert.valid_to), validFrom: certificateDate(cert.valid_from), issuer: issuerName(cert), trusted: socket.authorized, error: null })
    })
    socket.once('timeout', () => done(empty('unreachable')))
    socket.once('error', () => done(empty('unreachable')))
  })
}

export interface InstanceInfoDeps {
  auth: () => Auth
  pool: () => Pool
  /** Version de la console et configuration lues à la construction. */
  info: () => Omit<ConsoleInstanceInfo['console'], 'node' | 'uptimeSeconds'>
  tls: () => Promise<TlsCertificateInfo>
}

/** GET /api/console/instance : administrateur de l'instance seulement (401 sans session, 403 sinon). */
export function createInstanceInfoHandler(deps: InstanceInfoDeps) {
  return defineEventHandler(async (event): Promise<ConsoleInstanceInfo> => {
    const session = await deps.auth().api.getSession({ headers: new Headers(getRequestHeaders(event) as Record<string, string>) })
    if (!session) throw createError({ statusCode: 401, statusMessage: 'Unauthorized' })
    if (!isInstanceAdmin(session.user as { role?: string | null })) throw createError({ statusCode: 403, statusMessage: 'Forbidden' })
    const [accounts, tls] = await Promise.all([readAccountCounts(deps.pool()), deps.tls()])
    return {
      console: { ...deps.info(), node: process.version, uptimeSeconds: Math.floor(process.uptime()) },
      accounts,
      tls,
    }
  })
}
