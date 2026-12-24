// Traduction des erreurs de Better Auth : clé `errors.<CODE>` (fichiers de langue), sinon générique.

/** Codes d'erreur de Better Auth (et de la console) traduits dans `errors.<CODE>`. */
export const KNOWN_ERROR_CODES = [
  'INVALID_EMAIL_OR_PASSWORD',
  'EMAIL_NOT_VERIFIED',
  'INVALID_PASSWORD',
  'PASSWORD_TOO_SHORT',
  'PASSWORD_TOO_LONG',
  'INVALID_TOKEN',
  'USER_ALREADY_EXISTS',
  'USER_ALREADY_EXISTS_USE_ANOTHER_EMAIL',
  'INVALID_CODE',
  'INVALID_BACKUP_CODE',
  'INVALID_TWO_FACTOR_COOKIE',
  'TOO_MANY_ATTEMPTS_REQUEST_NEW_CODE',
  'SIGN_UP_REQUIRES_INVITATION',
  'SIGN_UP_INVALID',
  'SIGN_UP_CONSENT_REQUIRED',
  'SIGN_UP_EMAIL_REFUSED',
  'SIGN_UP_CAPTCHA_FAILED',
  'SIGN_UP_TOO_MANY',
  'SIGN_UP_FULL',
  'SIGN_UP_UNAVAILABLE',
  'SIGN_UP_LINK_INVALID',
  'SIGN_UP_ACCOUNT_EXISTS',
  'SIGN_UP_NOT_ELIGIBLE',
  'ONLY_OWNER_MANAGES_OWNERS',
  'ORGANIZATION_ALREADY_EXISTS',
  'ORGANIZATION_SLUG_ALREADY_TAKEN',
  'YOU_ARE_NOT_ALLOWED_TO_CREATE_A_NEW_ORGANIZATION',
  'YOU_ARE_NOT_ALLOWED_TO_INVITE_USERS_TO_THIS_ORGANIZATION',
  'USER_IS_ALREADY_A_MEMBER_OF_THIS_ORGANIZATION',
  'USER_IS_ALREADY_INVITED_TO_THIS_ORGANIZATION',
  'YOU_ARE_NOT_ALLOWED_TO_UPDATE_THIS_MEMBER',
  'YOU_ARE_NOT_ALLOWED_TO_DELETE_THIS_MEMBER',
  'YOU_CANNOT_LEAVE_THE_ORGANIZATION_AS_THE_ONLY_OWNER',
  'YOU_CANNOT_LEAVE_THE_ORGANIZATION_WITHOUT_AN_OWNER',
  'INVITATION_NOT_FOUND',
  'YOU_ARE_NOT_THE_RECIPIENT_OF_THE_INVITATION',
  'MEMBER_NOT_FOUND',
  'ORGANIZATION_NOT_EMPTY',
  'AMBIGUOUS_MEMBER_REFERENCE',
  'IMPERSONATION_FORBIDDEN',
  'AUDIT_WRITE_FAILED',
  'AI_SESSION_OPEN',
  'AI_SESSION_STATE_UNAVAILABLE',
  // Actions d'administration sur les membres (issue #315).
  'ACCOUNT_DISABLED',
  'ACCOUNT_SETUP_REQUIRED',
  'TWO_FACTOR_REQUIRED',
  'MEMBERSHIP_DISABLED',
  'REAUTH_REQUIRED',
  'CANNOT_ACT_ON_SELF',
  'LAST_OWNER',
  'MEMBER_ALREADY_DISABLED',
  'MEMBER_NOT_DISABLED',
  'TWO_FACTOR_NOT_ENABLED',
  'ACCOUNT_MANAGED_ELSEWHERE',
  'RESET_LINK_NOT_SENT',
  'RESET_LINK_RATE_LIMITED',
  'PASSWORD_UNCHANGED',
  'MEMBER_ACTION_FAILED',
] as const

/** Clé de traduction du message d'une erreur Better Auth (`errors.<CODE>`, sinon `errors.generic`). */
export function authErrorKey(error: { code?: string; status?: number } | null | undefined): string {
  const code = error?.code
  if (code && (KNOWN_ERROR_CODES as readonly string[]).includes(code)) return `errors.${code}`
  if (error?.status === 429) return 'errors.TOO_MANY_REQUESTS'
  if (error?.status === 403) return 'errors.FORBIDDEN'
  return 'errors.generic'
}

/**
 * Clé du message d'un appel qui a REJETÉ, sans réponse du serveur : le client Better Auth ne rend pas la
 * coupure dans `{ error }`, il relance l'exception de `fetch` (`TypeError` dans tous les navigateurs : réseau
 * coupé, serveur injoignable). Ce message ne dépend pas de la saisie : il ne dit rien de l'existence d'un compte.
 */
export function authExceptionKey(error: unknown): string {
  return error instanceof TypeError ? 'errors.NETWORK' : 'errors.generic'
}
