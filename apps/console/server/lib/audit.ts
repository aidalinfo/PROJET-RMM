// Journal d'audit des actions sensibles de la console (CDC S8, lot 1 critère 3) : chaque entrée est
// horodatée et nomme l'acteur, l'organisation, la cible et le résultat.
//
// La table d'audit appartient au schéma `rmm` porté par les services Rust (tâche `server-core`). Tant
// qu'elle n'existe pas, la console écrit ses entrées par `AuditSink` dans le journal structuré du
// serveur (une ligne JSON par entrée, clé `audit`). Brancher la table = fournir un autre `AuditSink`.

/** `denied` : refus d'autorisation (401, 403), quel que soit le code métier ; `failure` : autre échec. */
export type AuditResult = 'success' | 'failure' | 'denied'

export interface AuditEntry {
  occurredAt: string
  action: string
  result: AuditResult
  /** Acteur : un utilisateur, ou le système (`kind: 'system'`, ex. `system: 'stripe'` pour un webhook). */
  actor: { userId: string | null; email: string | null; kind?: 'user' | 'system'; system?: string }
  organizationId: string | null
  target: { type: string; id: string | null }
  ip: string | null
  /** Code d'erreur Better Auth en cas d'échec, ou précisions sans secret (rôle attribué…). */
  details: Record<string, string | null>
}

export interface AuditSink {
  record(entry: AuditEntry): Promise<void>
}

export function createLogAuditSink(write: (line: string) => void = (line) => console.info(line)): AuditSink {
  return {
    async record(entry) {
      write(JSON.stringify({ audit: entry }))
    },
  }
}

export function createMemoryAuditSink(): AuditSink & { entries: AuditEntry[] } {
  const entries: AuditEntry[] = []
  return {
    entries,
    async record(entry) {
      entries.push(entry)
    },
  }
}

type Body = Record<string, unknown> | undefined

function str(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null
}

function field(obj: unknown, key: string): unknown {
  return obj && typeof obj === 'object' ? (obj as Record<string, unknown>)[key] : undefined
}

export interface AuditDescription {
  action: string
  targetType: string
  targetId: string | null
  organizationId: string | null
  details: Record<string, string | null>
}

/**
 * Décrit l'entrée d'audit d'un appel à l'API de Better Auth, ou `null` si le chemin n'est pas une
 * action sensible. `returned` est la réponse de l'endpoint (absente ou erreur en cas d'échec).
 */
export function describeAuthAction(path: string, body: Body, returned: unknown): AuditDescription | null {
  const orgFromBody = str(field(body, 'organizationId'))
  switch (path) {
    case '/organization/create':
      return { action: 'organization.create', targetType: 'organization', targetId: str(field(returned, 'id')), organizationId: str(field(returned, 'id')), details: { name: str(field(body, 'name')), slug: str(field(body, 'slug')) } }
    case '/organization/update':
      return { action: 'organization.update', targetType: 'organization', targetId: orgFromBody ?? str(field(returned, 'id')), organizationId: orgFromBody ?? str(field(returned, 'id')), details: {} }
    case '/organization/delete':
      return { action: 'organization.delete', targetType: 'organization', targetId: orgFromBody, organizationId: orgFromBody, details: {} }
    case '/organization/invite-member':
      return { action: 'member.invite', targetType: 'invitation', targetId: str(field(returned, 'id')), organizationId: orgFromBody ?? str(field(returned, 'organizationId')), details: { email: str(field(body, 'email')), role: str(field(body, 'role')) } }
    case '/organization/cancel-invitation':
      return { action: 'invitation.cancel', targetType: 'invitation', targetId: str(field(body, 'invitationId')), organizationId: str(field(returned, 'organizationId')), details: {} }
    case '/organization/accept-invitation':
      return { action: 'invitation.accept', targetType: 'invitation', targetId: str(field(body, 'invitationId')), organizationId: str(field(field(returned, 'invitation'), 'organizationId')), details: {} }
    case '/organization/update-member-role':
      return { action: 'member.role.update', targetType: 'member', targetId: str(field(body, 'memberId')), organizationId: orgFromBody ?? str(field(returned, 'organizationId')), details: { role: Array.isArray(field(body, 'role')) ? (field(body, 'role') as string[]).join(',') : str(field(body, 'role')) } }
    case '/organization/remove-member':
      return { action: 'member.remove', targetType: 'member', targetId: str(field(body, 'memberIdOrEmail')), organizationId: orgFromBody ?? str(field(field(returned, 'member'), 'organizationId')), details: {} }
    case '/organization/leave':
      return { action: 'member.leave', targetType: 'organization', targetId: orgFromBody, organizationId: orgFromBody, details: {} }
    case '/subscription/upgrade':
    case '/subscription/cancel':
    case '/subscription/restore':
    case '/subscription/billing-portal': {
      // Facturation (lot 12) : l'organisation est le `referenceId` (sinon l'organisation active).
      const reference = str(field(body, 'referenceId'))
      const actions: Record<string, string> = { '/subscription/upgrade': 'billing.subscription.upgrade', '/subscription/cancel': 'billing.subscription.cancel', '/subscription/restore': 'billing.subscription.restore', '/subscription/billing-portal': 'billing.portal.open' }
      const action = actions[path] ?? 'billing.unknown'
      return { action, targetType: 'organization', targetId: reference, organizationId: reference, details: path === '/subscription/upgrade' ? { plan: str(field(body, 'plan')), annual: field(body, 'annual') === true ? 'true' : null } : {} }
    }
    case '/stripe/webhook':
      // Webhook Stripe : seul un REFUS est audité ici (signature invalide…). Les événements acceptés le
      // sont par billing.ts, une seule fois par événement.
      return returned === undefined ? { action: 'billing.webhook.rejected', targetType: 'webhook', targetId: null, organizationId: null, details: {} } : null
    case '/sign-in/email':
      return { action: 'auth.sign-in', targetType: 'user', targetId: str(field(field(returned, 'user'), 'id')), organizationId: null, details: { email: str(field(body, 'email')) } }
    case '/sign-up/email':
      return { action: 'auth.sign-up', targetType: 'user', targetId: str(field(field(returned, 'user'), 'id')), organizationId: null, details: { email: str(field(body, 'email')) } }
    case '/two-factor/verify-totp':
    case '/two-factor/verify-backup-code':
      return { action: 'auth.two-factor', targetType: 'user', targetId: str(field(field(returned, 'user'), 'id')), organizationId: null, details: { method: path.endsWith('totp') ? 'totp' : 'backup-code' } }
    case '/two-factor/enable':
    case '/two-factor/disable':
      return { action: path === '/two-factor/enable' ? 'user.two-factor.enable' : 'user.two-factor.disable', targetType: 'user', targetId: null, organizationId: null, details: {} }
    case '/change-password':
      return { action: 'user.password.change', targetType: 'user', targetId: null, organizationId: null, details: {} }
    case '/reset-password':
      return { action: 'user.password.reset', targetType: 'user', targetId: null, organizationId: null, details: {} }
    // Serveur d'autorisation du MCP (spec MCP §4.1) : inscription dynamique d'un client (sans session :
    // journal de l'instance) et décision de la personne sur l'écran de consentement. La révocation passe
    // par la route de la console (`mcp_client.revoke`, mcp-handlers.ts).
    case '/oauth2/register':
      return { action: 'mcp_client.register', targetType: 'oauth_client', targetId: str(field(returned, 'client_id')), organizationId: null, details: { clientName: str(field(body, 'client_name')) } }
    case '/oauth2/consent': {
      // Client : renseigné par auth.ts (`recordAudit`) seulement si la demande signée est vérifiée.
      const accept = field(body, 'accept')
      return { action: 'mcp_client.consent', targetType: 'oauth_client', targetId: null, organizationId: null, details: { accepted: accept === true ? 'true' : accept === false ? 'false' : null } }
    }
    case '/two-factor/generate-backup-codes':
      return { action: 'user.two-factor.backup-codes', targetType: 'user', targetId: null, organizationId: null, details: {} }
    // Sessions de la personne : en fermer une, toutes, ou toutes sauf la courante (coupe aussi ses accès
    // MCP, auth.ts `OAUTH_REVOKING_PATHS`). Le jeton de session n'est jamais écrit.
    case '/revoke-session':
    case '/revoke-sessions':
    case '/revoke-other-sessions':
      return { action: `user.${path.slice(1)}`, targetType: 'user', targetId: null, organizationId: null, details: {} }
    // Le destinataire décline : l'organisation de l'invitation, rendue par Better Auth.
    case '/organization/reject-invitation':
      return { action: 'invitation.reject', targetType: 'invitation', targetId: str(field(body, 'invitationId')), organizationId: str(field(field(returned, 'invitation'), 'organizationId')), details: {} }
    case '/admin/set-role':
    case '/admin/create-user':
    case '/admin/update-user':
    case '/admin/ban-user':
    case '/admin/unban-user':
    case '/admin/remove-user':
    case '/admin/set-user-password':
    case '/admin/impersonate-user':
    case '/admin/stop-impersonating':
    case '/admin/revoke-user-sessions':
      return { action: `admin.${path.slice('/admin/'.length)}`, targetType: 'user', targetId: str(field(body, 'userId')), organizationId: null, details: { role: str(field(body, 'role')) } }
    // Session désignée par son jeton (jamais écrit) : la cible est le compte, lu par auth.ts quand il le peut.
    case '/admin/revoke-user-session':
      return { action: 'admin.revoke-user-session', targetType: 'user', targetId: null, organizationId: null, details: {} }
    default:
      return null
  }
}

/** Codes des refus de la garde des sessions d'agent IA (auth.ts, `refuseWhileAiSession`). */
export const AI_SESSION_REFUSAL_CODES: ReadonlySet<string> = new Set(['AI_SESSION_OPEN', 'AI_SESSION_STATE_UNAVAILABLE'])

/** Action d'audit d'une requête refusée par la garde des sessions d'agent IA. */
export const AI_SESSION_REFUSAL_ACTION = 'auth.ai_session.denied'

/**
 * Entrée d'audit d'une requête refusée par la garde des sessions d'agent IA (issue #49) : TOUJOURS une
 * entrée, que le chemin soit décrit par `describeAuthAction` ou non (profil, URI du TOTP,
 * `GET /oauth2/authorize`, route ajoutée plus tard). Une seule action pour tous ces refus, que le journal
 * filtre d'un coup ; l'action demandée, sa cible et ses précisions sont reprises quand elles sont connues.
 */
export function describeAiSessionRefusal(path: string, method: string | null, described: AuditDescription | null): AuditDescription {
  return {
    action: AI_SESSION_REFUSAL_ACTION,
    targetType: described?.targetType ?? 'user',
    targetId: described?.targetId ?? null,
    organizationId: described?.organizationId ?? null,
    details: { ...(described?.details ?? {}), requestedAction: described?.action ?? null, path, method },
  }
}

/** Action d'audit d'une écriture refusée à une session ouverte sous l'identité d'un membre (#72). */
export const IMPERSONATION_REFUSAL_ACTION = 'auth.impersonation.denied'

/** Même forme que `describeAiSessionRefusal` : une entrée par refus, chemin décrit ou non. */
export function describeImpersonationRefusal(path: string, method: string | null, described: AuditDescription | null): AuditDescription {
  return { ...describeAiSessionRefusal(path, method, described), action: IMPERSONATION_REFUSAL_ACTION }
}

/**
 * Entrée d'audit d'une autorisation MCP refusée parce que la liste d'IP d'une organisation que le jeton
 * porterait refuse l'adresse (issue #150, `mcp-consent-ip.ts`) : `authorize`, `continue`, `consent`, ou
 * une connexion qui aurait émis un code. Même forme que `describeAiSessionRefusal`.
 */
export function describeConsentIpRefusal(path: string, method: string | null, described: AuditDescription | null): AuditDescription {
  return {
    action: 'mcp_client.ip_denied',
    targetType: described?.targetType ?? 'user',
    targetId: described?.targetId ?? null,
    organizationId: null,
    details: { ...(described?.details ?? {}), requestedAction: described?.action ?? null, path, method },
  }
}

/**
 * Chemins de Better Auth qui MODIFIENT un état et ne sont pas audités, avec la raison. Tout autre chemin
 * modifiant (méthode POST) doit être décrit par `describeAuthAction` : figé par un test qui parcourt
 * les endpoints de l'instance (issue #24).
 */
export const UNAUDITED_MUTATING_PATHS: Readonly<Record<string, string>> = {
  '/sign-out': 'fin de la session de la personne, sans effet sur ses droits',
  '/update-session': 'organisation active, aucune donnée modifiée',
  '/update-user': 'nom et image de la personne',
  '/organization/set-active': 'organisation active de la session',
  '/organization/check-slug': 'lecture',
  '/organization/get-invitation': 'lecture',
  '/send-verification-email': 'envoi de courriel, limité en débit',
  '/request-password-reset': 'envoi de courriel, limité en débit ; la réinitialisation est auditée',
  '/verify-password': 'contrôle, aucune modification',
  '/two-factor/get-totp-uri': 'lecture (mot de passe exigé)',
  '/two-factor/send-otp': 'non utilisé (TOTP seulement)',
  '/two-factor/verify-otp': 'non utilisé (TOTP seulement)',
  '/admin/has-permission': 'lecture',
  '/admin/list-users': 'lecture',
  '/admin/list-user-sessions': 'lecture',
  '/admin/get-user': 'lecture',
  '/token': 'émission du jeton de la couture, à chaque appel de la console',
  '/jwks': 'clés publiques',
  '/stripe/webhook': 'audité par billing.ts (refus ici, événements acceptés là-bas)',
  '/get-session': 'lecture',
  '/organization/has-permission': 'lecture',
  // Comptes sociaux et changement d'adresse ou suppression par la personne : non configurés, l'endpoint
  // refuse (aucun fournisseur social, `changeEmail` et `deleteUser` désactivés).
  '/sign-in/social': 'aucun fournisseur social configuré',
  '/callback/:id': 'aucun fournisseur social configuré',
  '/link-social': 'aucun fournisseur social configuré',
  '/unlink-account': 'aucun fournisseur social configuré',
  '/refresh-token': 'aucun fournisseur social configuré',
  '/get-access-token': 'aucun fournisseur social configuré',
  '/change-email': 'changement d’adresse désactivé',
  '/delete-user': 'suppression par la personne désactivée',
  // Points du protocole OAuth du MCP : la décision de la personne (`/oauth2/consent`) et l'inscription
  // d'un client sont auditées ; le reste est le parcours ou l'usage des jetons par le client.
  '/oauth2/authorize': 'parcours ; la décision est auditée (/oauth2/consent)',
  '/oauth2/continue': 'parcours ; la décision est auditée (/oauth2/consent)',
  '/oauth2/token': 'échange ou rafraîchissement par le client, après un consentement audité',
  '/oauth2/introspect': 'lecture par le client',
  '/oauth2/revoke': 'le client renonce à son propre jeton',
  '/oauth2/userinfo': 'lecture',
  '/oauth2/public-client-prelogin': 'lecture (nom et logo du client)',
}

/**
 * Action d'administration de l'instance (plugin admin) : son audit est exigé. Une réussite qui ne peut
 * être auditée répond par une erreur (auth.ts, issue #24).
 */
export function isAuditedAdminAction(path: string): boolean {
  return path.startsWith('/admin/') && describeAuthAction(path, undefined, undefined) !== null
}
