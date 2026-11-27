// Commande d'installation de l'agent : le jeton ne figure jamais dans la commande (S11).
import { describe, expect, it } from 'vitest'

import { agentServerUrl, buildInstallCommand } from '../../app/utils/install-command'

const PIN = 'ab'.repeat(32)

describe('agentServerUrl', () => {
  it('ajoute le chemin du WebSocket des agents quand il manque', () => {
    expect(agentServerUrl('wss://agents.exemple.fr')).toBe('wss://agents.exemple.fr/agent')
    expect(agentServerUrl('wss://agents.exemple.fr:8443/')).toBe('wss://agents.exemple.fr:8443/agent')
  })

  it('garde un chemin déjà donné', () => {
    expect(agentServerUrl('wss://rmm.exemple.fr:8443/agent')).toBe('wss://rmm.exemple.fr:8443/agent')
  })

  it('ne double pas `/agent` quand le serveur le donne déjà (RMM_AGENT_PUBLIC_URL de la recette)', () => {
    expect(agentServerUrl('wss://agents.rmm.localhost/agent')).toBe('wss://agents.rmm.localhost/agent')
    expect(agentServerUrl(' wss://agents.rmm.localhost/agent ')).toBe('wss://agents.rmm.localhost/agent')
    expect(buildInstallCommand({ agent_url: 'wss://agents.rmm.localhost/agent', server_cert_fingerprint: PIN }, 'x')).toContain("--server-url 'wss://agents.rmm.localhost/agent'")
  })

  it('refuse ce qui n’est pas du wss', () => {
    expect(agentServerUrl('ws://agents.exemple.fr')).toBeNull()
    expect(agentServerUrl('https://agents.exemple.fr')).toBeNull()
    expect(agentServerUrl('pas une url')).toBeNull()
  })
})

describe('buildInstallCommand', () => {
  it('lit le jeton au clavier et le passe sur l’entrée standard', () => {
    const cmd = buildInstallCommand({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, 'Jeton d’enrôlement')
    expect(cmd).toBe(`$token = Read-Host -Prompt 'Jeton d’enrôlement'; $token | .\\rmm-agent.exe install --server-url 'wss://agents.exemple.fr/agent' --pin '${PIN}' --enrollment-token-file -`)
    expect(cmd).toMatch(/--enrollment-token-file -$/)
  })

  it('échappe les apostrophes de l’invite', () => {
    const cmd = buildInstallCommand({ agent_url: 'wss://a.exemple.fr/agent', server_cert_fingerprint: PIN }, "Jeton d'enrôlement")
    expect(cmd).toContain("-Prompt 'Jeton d''enrôlement'")
  })

  it('pas de commande trompeuse sans URL ou sans empreinte valide', () => {
    expect(buildInstallCommand({ agent_url: null, server_cert_fingerprint: PIN }, 'x')).toBeNull()
    expect(buildInstallCommand({ agent_url: 'wss://a.exemple.fr', server_cert_fingerprint: null }, 'x')).toBeNull()
    expect(buildInstallCommand({ agent_url: 'wss://a.exemple.fr', server_cert_fingerprint: "ab'; rm" }, 'x')).toBeNull()
  })
})
