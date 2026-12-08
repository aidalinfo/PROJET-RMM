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
] as const

/** Clé de traduction du message d'une erreur Better Auth (`errors.<CODE>`, sinon `errors.generic`). */
export function authErrorKey(error: { code?: string; status?: number } | null | undefined): string {
  const code = error?.code
  if (code && (KNOWN_ERROR_CODES as readonly string[]).includes(code)) return `errors.${code}`
  if (error?.status === 429) return 'errors.TOO_MANY_REQUESTS'
  if (error?.status === 403) return 'errors.FORBIDDEN'
  return 'errors.generic'
}
