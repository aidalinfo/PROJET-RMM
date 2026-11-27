// Commande d'installation de l'agent Windows (docs/exploitation/binaires-agent.md §5).
//
// Le jeton d'enrôlement n'est **jamais un argument** (S11) : la commande le lit au clavier
// (`Read-Host`), puis le passe sur l'entrée standard de l'agent (`--enrollment-token-file -`). Il
// n'apparaît ni dans la liste des processus, ni dans l'historique de PowerShell, ni dans le texte copié.

/** Chemin du WebSocket des agents sur la passerelle (crates/server-gateway, `AGENT_PATH`). */
export const AGENT_WS_PATH = '/agent'

/** URL du plan agent donnée à l'installation : `wss://agents.exemple.fr` → `wss://agents.exemple.fr/agent`. */
export function agentServerUrl(agentUrl: string): string | null {
  const text = agentUrl.trim()
  let url: URL
  try {
    url = new URL(text)
  } catch {
    return null
  }
  if (url.protocol !== 'wss:') return null
  if (url.pathname === '' || url.pathname === '/') url.pathname = AGENT_WS_PATH
  return url.toString()
}

function psQuote(text: string): string {
  return `'${text.replace(/'/g, "''")}'`
}

export interface InstallInfo {
  agent_url?: string | null
  server_cert_fingerprint?: string | null
}

/** Commande PowerShell (invite administrateur) ; `null` si le serveur n'a pas l'URL ou l'empreinte. */
export function buildInstallCommand(info: InstallInfo, tokenPrompt: string): string | null {
  const url = info.agent_url ? agentServerUrl(info.agent_url) : null
  const pin = info.server_cert_fingerprint?.trim()
  if (!url || !pin || !/^[0-9A-Fa-f:]+$/.test(pin)) return null
  return `$token = Read-Host -Prompt ${psQuote(tokenPrompt)}; $token | .\\rmm-agent.exe install --server-url ${psQuote(url)} --pin ${psQuote(pin)} --enrollment-token-file -`
}
