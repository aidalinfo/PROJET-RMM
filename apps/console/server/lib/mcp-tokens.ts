// Jetons, consentements et codes du fournisseur OAuth du MCP (`@better-auth/oauth-provider`), lus et
// supprimés par la console : « Mes connexions », révocation par la personne, et coupure de tous les accès
// d'un compte quand son mot de passe change ou qu'il est banni (crochets de auth.ts). Le fournisseur
// ÉCRIT ces lignes ; la console n'en crée aucune. Module sans h3 : importé par auth.ts.
import type { Pool, PoolClient } from 'pg'

/** Liste stockée par Better Auth (`string[]`) : tableau, ou JSON selon l'adaptateur. */
export function stringList(value: unknown): string[] {
  if (Array.isArray(value)) return value.filter((v): v is string => typeof v === 'string')
  if (typeof value === 'string') {
    try {
      return stringList(JSON.parse(value))
    } catch {
      return []
    }
  }
  return []
}

export function hostOf(uri: string | undefined): string | null {
  try {
    return uri ? new URL(uri).host : null
  } catch {
    return null
  }
}

/**
 * Code d'autorisation en attente : ligne de `verification` dont la valeur est le JSON du fournisseur
 * (`{"type":"authorization_code","query":{…client_id…},"userId":…}`, oauth-provider 1.7.28,
 * `redirectWithAuthorizationCode`). Les autres lignes (courriel, mot de passe) ne sont pas du JSON :
 * le `case` garantit qu'aucune n'est convertie.
 */
const CODE_VALUE = `(case when "value" like '{"type":"authorization_code"%' then "value"::jsonb end)`
const PENDING_CODE = `"value" like '{"type":"authorization_code"%'`

export interface McpConnection {
  clientId: string
  name: string
  /** Hôte de la première URL de retour : c'est lui qui reçoit l'accès, et qui se reconnaît. */
  host: string | null
  /** Premier consentement de la personne pour ce client. */
  createdAt: string
}

/** Clients autorisés par `userId` : on part des CONSENTEMENTS (le consentement EST l'autorisation). */
export async function listMcpConnections(pool: Pool, userId: string): Promise<McpConnection[]> {
  const res = await pool.query<{ clientId: string; name: string | null; redirectUris: unknown; createdAt: Date }>(
    `select c."clientId", c."name", c."redirectUris", min(k."createdAt") as "createdAt"
       from "oauthConsent" k
       join "oauthClient" c on c."clientId" = k."clientId"
      where k."userId" = $1
      group by c."clientId", c."name", c."redirectUris"
      order by min(k."createdAt") desc, c."clientId" asc`,
    [userId],
  )
  return res.rows.map((r) => ({
    clientId: r.clientId,
    name: r.name || r.clientId,
    host: hostOf(stringList(r.redirectUris)[0]),
    createdAt: new Date(r.createdAt).toISOString(),
  }))
}

/**
 * Révocation = jetons d'accès, de rafraîchissement ET consentement de cette personne pour ce client, en
 * UNE transaction : sans le consentement, le client serait ré-autorisé sans écran ; sans le
 * rafraîchissement, il obtiendrait un jeton neuf ; sans les codes d'autorisation en attente (table
 * `verification`, 10 minutes), il en échangerait un déjà délivré. La ligne `oauthClient` reste (partagée entre les
 * personnes). Un JWT d'accès déjà émis reste valable jusqu'à son échéance (5 minutes au plus). Rend le
 * nombre de lignes supprimées.
 */
export async function revokeMcpConnection(pool: Pool, userId: string, clientId: string): Promise<number> {
  const client = await pool.connect()
  try {
    await client.query('begin')
    await client.query(`delete from "verification" where ${PENDING_CODE} and ${CODE_VALUE}->>'userId' = $1 and ${CODE_VALUE}->'query'->>'client_id' = $2`, [userId, clientId])
    const access = await client.query(`delete from "oauthAccessToken" where "userId" = $1 and "clientId" = $2`, [userId, clientId])
    const refresh = await client.query(`delete from "oauthRefreshToken" where "userId" = $1 and "clientId" = $2`, [userId, clientId])
    const consents = await client.query(`delete from "oauthConsent" where "userId" = $1 and "clientId" = $2`, [userId, clientId])
    await client.query('commit')
    // Un code en attente seul ne compte pas : il n'est pas une connexion (404 si rien d'autre).
    return (access.rowCount ?? 0) + (refresh.rowCount ?? 0) + (consents.rowCount ?? 0)
  } catch (error) {
    await client.query('rollback')
    throw error
  } finally {
    client.release()
  }
}


/**
 * Coupe TOUS les accès OAuth d'un compte (tous clients) : jetons d'accès et de rafraîchissement, codes en
 * attente. Les consentements restent : la personne n'a rien retiré, elle devra seulement se reconnecter.
 * Rend le nombre de jetons supprimés.
 */
export async function revokeOAuthTokensOfUser(db: Pool | PoolClient, userId: string): Promise<number> {
  await db.query(`delete from "verification" where ${PENDING_CODE} and ${CODE_VALUE}->>'userId' = $1`, [userId])
  const access = await db.query(`delete from "oauthAccessToken" where "userId" = $1`, [userId])
  const refresh = await db.query(`delete from "oauthRefreshToken" where "userId" = $1`, [userId])
  return (access.rowCount ?? 0) + (refresh.rowCount ?? 0)
}
