// Noms affichés pour une demande d'action d'un agent IA (MCP v2) : la personne pour qui l'agent agit
// (membres de l'organisation active, servis par la console) et l'application cliente (connexions MCP de
// la personne connectée, `/api/console/mcp-clients`). Une application qu'on n'a pas autorisée soi-même
// (demande d'un autre membre) n'y figure pas : son identifiant OAuth est affiché tel quel.

interface Member {
  userId: string
  name: string
  email: string
}

interface McpConnection {
  clientId: string
  name: string
}

export function useAiActionLabels() {
  const members = ref<Record<string, string>>({})
  const clients = ref<Record<string, string>>({})

  async function load(): Promise<void> {
    const [memberList, clientList] = await Promise.all([
      $fetch<Member[]>('/api/console/members').catch(() => [] as Member[]),
      $fetch<McpConnection[]>('/api/console/mcp-clients').catch(() => [] as McpConnection[]),
    ])
    members.value = Object.fromEntries(memberList.map((m) => [m.userId, m.name || m.email]))
    clients.value = Object.fromEntries(clientList.map((c) => [c.clientId, c.name]))
  }

  /** Nom d'un membre, ou son identifiant s'il n'est pas (ou plus) dans l'organisation. */
  const person = (userId: string | null | undefined): string => (userId ? (members.value[userId] ?? userId) : '')
  /** Nom du client OAuth s'il est connu, sinon son identifiant. */
  const client = (clientId: string): string => clients.value[clientId] ?? clientId

  return { load, person, client }
}
