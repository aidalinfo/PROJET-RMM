// Acteur d'une action faite depuis une session de la console (S8, issue #6) : la personne connectée ou, pour
// une session ouverte sous l'identité d'un membre (`impersonatedBy`, plugin admin), l'administrateur RÉEL ;
// le membre représenté est alors en détail. Une seule règle pour tous les journaux de la console : audit de
// Better Auth (`auth.ts`), actions sur un membre (`member-admin.ts`), révocation d'un client MCP
// (`mcp-handlers.ts`), refus pendant une session d'agent IA (`ai-session-guard.ts`) ou sous une identité
// empruntée (`impersonation-guard.ts`, qui refuse les écritures).
//
// Seule l'ATTRIBUTION se décide ici, pas les droits.

import type { Pool } from 'pg'

export interface ActorSession {
  user: { id: string; email: string; name?: string | null }
  session: object
}

export interface SessionActor {
  /** Acteur à inscrire au journal. */
  actor: { userId: string; email: string | null }
  /** Nom de l'acteur, pour un courriel. */
  name: string
  /** À joindre aux détails de l'entrée d'audit ; vide hors de ce cas. */
  details: Record<string, string>
}

/** L'administrateur réel d'une session ouverte sous l'identité d'un membre, sinon `null`. */
export function impersonatorOf(session: object | null | undefined): string | null {
  const value = (session as { impersonatedBy?: unknown } | null | undefined)?.impersonatedBy
  return typeof value === 'string' && value.length > 0 ? value : null
}

/**
 * Acteur de la session. Compte de l'administrateur illisible ou supprimé : son identifiant suffit à
 * l'attribution, l'adresse est nulle ; l'entrée d'audit n'est ni perdue ni attribuée au membre.
 */
export async function sessionActor(pool: Pick<Pool, 'query'>, { user, session }: ActorSession): Promise<SessionActor> {
  const impersonatedBy = impersonatorOf(session)
  if (!impersonatedBy) return { actor: { userId: user.id, email: user.email }, name: user.name || user.email, details: {} }
  let account: { email: string; name: string | null } | undefined
  try {
    account = (await pool.query<{ email: string; name: string | null }>(`select "email", "name" from "user" where "id" = $1 limit 1`, [impersonatedBy])).rows[0]
  } catch (error) {
    console.error('[audit] compte de l’administrateur illisible', impersonatedBy, error)
  }
  return {
    actor: { userId: impersonatedBy, email: account?.email ?? null },
    name: account?.name || account?.email || impersonatedBy,
    details: { impersonatedBy, impersonatedUserId: user.id },
  }
}
