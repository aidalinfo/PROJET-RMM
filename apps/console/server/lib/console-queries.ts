// Lectures propres à la console, en complément des endpoints de Better Auth.
//
// Cloisonnement (CDC §7.5, C1/C2) : l'organisation n'est JAMAIS un paramètre de la requête HTTP ; elle
// vient de la session (organisation active), et l'appartenance de l'appelant est revérifiée dans la
// requête SQL elle-même.

import type { Pool } from 'pg'

import { can } from '../../shared/access'

export interface MemberRow {
  memberId: string
  userId: string
  name: string
  email: string
  image: string | null
  role: string
  /** État de la double authentification : `null` pour qui ne gère pas les membres (lecteur, technicien). */
  twoFactorEnabled: boolean | null
  joinedAt: string
  lastSignInAt: string | null
  /**
   * Accès désactivé : appartenance désactivée par un administrateur de l'organisation (issue #315), ou
   * compte banni par l'administrateur de l'instance (plugin admin, bannissement non échu ; même règle que
   * `isBanned`).
   * Seul qui gère les membres le voit (#125, arbitrage de la designeuse) : pour les autres, les comptes
   * désactivés ne sont pas rendus et ce champ vaut toujours `false`.
   */
  disabled: boolean
  /** Appartenance désactivée par l'organisation : seule cause que « Réactiver l'accès » lève (pas un bannissement de l'instance). */
  membershipDisabled: boolean
  /** Exigences posées sur le compte (issue #315) : `null` pour qui ne gère pas les membres. */
  twoFactorRequired: boolean | null
  passwordChangeRequired: boolean | null
}

export class NotAMemberError extends Error {
  override name = 'NotAMemberError'
}

/** Membres de `organizationId`, si `viewerUserId` en est membre ; sinon `NotAMemberError`. */
export async function listOrganizationMembers(pool: Pool, viewerUserId: string, organizationId: string): Promise<MemberRow[]> {
  const res = await pool.query<{
    memberId: string
    userId: string
    name: string
    email: string
    image: string | null
    role: string
    twoFactorEnabled: boolean | null
    joinedAt: Date
    lastSignInAt: Date | null
    disabled: boolean
    membershipDisabled: boolean
    twoFactorRequired: boolean | null
    passwordChangeRequired: boolean | null
    viewerRole: string | null
  }>(
    `select m."id" as "memberId", u."id" as "userId", u."name", u."email", u."image", m."role",
            u."twoFactorEnabled", m."createdAt" as "joinedAt",
            (select max(s."createdAt") from "session" s where s."userId" = u."id") as "lastSignInAt",
            (m."disabledAt" is not null or (u."banned" is true and (u."banExpires" is null or u."banExpires" > now()))) as "disabled",
            (m."disabledAt" is not null) as "membershipDisabled",
            u."twoFactorRequired", u."passwordChangeRequired",
            (select v."role" from "member" v where v."organizationId" = $1 and v."userId" = $2 limit 1) as "viewerRole"
       from "member" m
       join "user" u on u."id" = m."userId"
      where m."organizationId" = $1
        and exists (select 1 from "member" v where v."organizationId" = $1 and v."userId" = $2)
      order by u."name" asc`,
    [organizationId, viewerUserId],
  )
  if (res.rows.length === 0) throw new NotAMemberError('not a member of the active organisation')
  // L'état 2FA de chacun ne sert qu'à qui gère les membres (propriétaire, administrateur).
  const seesTwoFactor = can(res.rows[0]?.viewerRole ?? null, 'member', 'update')
  // Les comptes désactivés aussi : un membre ne voit que les comptes actifs.
  const visible = seesTwoFactor ? res.rows : res.rows.filter((r) => r.disabled !== true)
  return visible.map((r) => ({
    memberId: r.memberId,
    userId: r.userId,
    name: r.name,
    email: r.email,
    image: r.image,
    role: r.role,
    twoFactorEnabled: seesTwoFactor ? r.twoFactorEnabled === true : null,
    joinedAt: r.joinedAt.toISOString(),
    lastSignInAt: r.lastSignInAt ? r.lastSignInAt.toISOString() : null,
    disabled: r.disabled === true,
    membershipDisabled: r.membershipDisabled === true,
    twoFactorRequired: seesTwoFactor ? r.twoFactorRequired === true : null,
    passwordChangeRequired: seesTwoFactor ? r.passwordChangeRequired === true : null,
  }))
}

export interface InvitationInfo {
  email: string
  organizationName: string
  inviterName: string
  role: string
  accountExists: boolean
}

/**
 * Ce que la page d'acceptation affiche à un destinataire pas encore connecté. L'identifiant de
 * l'invitation (32 caractères aléatoires) n'est connu que du destinataire du courriel. `null` si
 * l'invitation n'existe pas, n'est plus en attente ou a expiré : on ne distingue pas ces cas.
 */
export async function findPendingInvitation(pool: Pool, invitationId: string): Promise<InvitationInfo | null> {
  const res = await pool.query<{ email: string; organizationName: string; inviterName: string; role: string; accountExists: boolean }>(
    `select i."email", o."name" as "organizationName", u."name" as "inviterName", i."role",
            exists (select 1 from "user" x where lower(x."email") = lower(i."email")) as "accountExists"
       from "invitation" i
       join "organization" o on o."id" = i."organizationId"
       join "user" u on u."id" = i."inviterId"
      where i."id" = $1 and i."status" = 'pending' and i."expiresAt" > now()
      limit 1`,
    [invitationId],
  )
  return res.rows[0] ?? null
}
