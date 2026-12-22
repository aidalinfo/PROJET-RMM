// Plafond commun des courriels demandés SANS SESSION vers une même adresse (ADR 0035 § 4.2) : inscription libre,
// réinitialisation du mot de passe, vérification d'adresse. Une adresse compte de la même façon qu'elle ait un
// compte ou non, et la réponse à l'appelant ne dit jamais qu'un envoi a été retenu.
//
// Un envoi retenu ne bloque pas la personne : chaque fenêtre ne dépasse pas la durée de validité des liens
// (24 heures pour l'inscription, 30 minutes pour la réinitialisation). Quand un envoi est retenu, un lien encore
// valable est donc déjà dans la boîte. La réinitialisation garde toujours ses places : les autres courriels n'en
// prennent que deux sur cinq.
//
// Hors plafond : les courriels d'une personne connectée (invitation, action d'un administrateur).
import { createHmac, randomBytes } from 'node:crypto'

import type { Pool } from 'pg'

import { SIGNUP_LEDGER_TABLE } from './schema'

export type PublicMailKind = 'signup' | 'reset' | 'verify'

/** Un courriel de cette sorte peut-il partir vers cette adresse ? Compté s'il le peut. */
export type PublicMailGate = (email: string, kind: PublicMailKind) => Promise<boolean>

export const PUBLIC_MAIL_LIMITS = {
  /** Secondes entre deux courriels de même sorte. */
  intervalSeconds: 60,
  /** Fenêtre commune, en minutes ; au plus la validité d'un lien de réinitialisation (auth.ts, `RESET_TTL_SECONDS`). */
  windowMinutes: 30,
  /** Toutes sortes confondues, par fenêtre. */
  perWindow: 5,
  /** Dont, hors réinitialisation. */
  otherPerWindow: 2,
  /** Inscription, sur 24 heures : au plus la validité du lien d'inscription. */
  signupPerDay: 3,
} as const

export function publicMailKey(secret: string, email: string): string {
  return createHmac('sha256', secret).update(`public-mail:${email.trim().toLowerCase()}`).digest('hex')
}

export function createPublicMailGate(pool: Pool, secret: string): PublicMailGate {
  return async (email, kind) => {
    const key = publicMailKey(secret, email)
    const limits = PUBLIC_MAIL_LIMITS
    const client = await pool.connect()
    try {
      await client.query('begin')
      // Une adresse à la fois : deux demandes simultanées ne prennent pas la même place.
      await client.query('select pg_advisory_xact_lock(hashtextextended($1, 0))', [key])
      const res = await client.query<{ recent: number; total: number; other: number; day: number }>(
        `select count(*) filter (where "reference" = $2 and "createdAt" > now() - make_interval(secs => $3))::int as "recent",
                count(*) filter (where "createdAt" > now() - make_interval(mins => $4))::int as "total",
                count(*) filter (where "reference" <> 'reset' and "createdAt" > now() - make_interval(mins => $4))::int as "other",
                count(*) filter (where "reference" = 'signup')::int as "day"
           from "${SIGNUP_LEDGER_TABLE}" where "kind" = 'mail' and "key" = $1 and "createdAt" > now() - interval '24 hours'`,
        [key, kind, limits.intervalSeconds, limits.windowMinutes],
      )
      const sent = res.rows[0] ?? { recent: 0, total: 0, other: 0, day: 0 }
      const admitted =
        sent.recent === 0 &&
        sent.total < limits.perWindow &&
        (kind === 'reset' || sent.other < limits.otherPerWindow) &&
        (kind !== 'signup' || sent.day < limits.signupPerDay)
      if (admitted) {
        await client.query(`insert into "${SIGNUP_LEDGER_TABLE}" ("id", "kind", "key", "reference", "createdAt") values ($1, 'mail', $2, $3, now())`, [randomBytes(16).toString('hex'), key, kind])
      }
      await client.query('commit')
      return admitted
    } catch (error) {
      await client.query('rollback').catch((rollbackError: unknown) => console.error('[courriel] annulation impossible', rollbackError))
      throw error
    } finally {
      client.release()
    }
  }
}

/** Envoi en arrière-plan, s'il est admis : ni son existence ni sa durée ne se lisent dans la réponse. */
export function sendPublicMail(gate: PublicMailGate, kind: PublicMailKind, email: string, send: () => Promise<void>): void {
  const run = async () => {
    if (await gate(email, kind)) await send()
  }
  void run().catch((error: unknown) => console.error(`[courriel] envoi impossible (${kind})`, error))
}
