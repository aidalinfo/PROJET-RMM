// Journal d'audit des actions sensibles de la console (CDC S8, lot 1 critère 3) : chaque entrée est
// horodatée et nomme l'acteur, l'organisation, la cible et le résultat.
//
// La table d'audit appartient au schéma `rmm` porté par les services Rust (tâche `server-core`). Tant
// qu'elle n'existe pas, la console écrit ses entrées par `AuditSink` dans le journal structuré du
// serveur (une ligne JSON par entrée, clé `audit`). Brancher la table = fournir un autre `AuditSink`.

export type AuditResult = 'success' | 'failure'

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
    case '/admin/set-role':
    case '/admin/create-user':
    case '/admin/ban-user':
    case '/admin/unban-user':
    case '/admin/remove-user':
    case '/admin/set-user-password':
    case '/admin/impersonate-user':
      return { action: `admin.${path.slice('/admin/'.length)}`, targetType: 'user', targetId: str(field(body, 'userId')), organizationId: null, details: { role: str(field(body, 'role')) } }
    default:
      return null
  }
}
