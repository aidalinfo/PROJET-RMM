// Clé d'une invitation (S10, issue #8) : HMAC-SHA256 du secret Better Auth et de l'identifiant de
// l'invitation, portée par le seul lien du courriel (`/invitation/<id>?k=<clé>`). L'identifiant est
// connu de celui qui invite (réponse d'`invite-member`, liste des invitations) ; la clé, non : elle
// n'est jamais rendue par l'API ni stockée. Créer un compte depuis une invitation (adresse marquée
// vérifiée) exige la clé : c'est elle qui prouve la réception du courriel.
import { createHmac, timingSafeEqual } from 'node:crypto'

export function invitationKey(secret: string, invitationId: string): string {
  return createHmac('sha256', secret).update(`rmm-invitation:${invitationId}`).digest('base64url')
}

/** `key` est-elle la clé de l'invitation `invitationId` ? Comparaison à temps constant. */
export function isInvitationKey(secret: string, invitationId: string, key: unknown): boolean {
  if (typeof key !== 'string' || !key) return false
  const expected = Buffer.from(invitationKey(secret, invitationId))
  const given = Buffer.from(key)
  return given.length === expected.length && timingSafeEqual(given, expected)
}
