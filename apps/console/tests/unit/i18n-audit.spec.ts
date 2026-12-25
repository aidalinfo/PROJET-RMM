// Libellés du journal d'audit (#48) : tout type d'événement émis par les crates serveur est traduit en
// français et en anglais. Sans clé, `/audit` affiche l'identifiant brut.
//
// Les noms d'action sont des `&'static str` : ils figurent tous en toutes lettres dans les sources, qu'ils
// soient passés à `AuditEvent::new` ou choisis par une variable, une constante ou un `match`. On relève donc
// toute chaîne de la forme `famille.verbe` hors tests ; celles qui ne sont pas des actions sont listées.
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

import { IMPERSONATION_REFUSAL_ACTION } from '../../server/lib/audit'

const CRATES = fileURLToPath(new URL('../../../../crates', import.meta.url))

/** Chaînes pointées des crates serveur qui ne sont pas des actions (colonnes, tables, noms d'hôte…). */
const NOT_ACTIONS = new Set([
  'agent_releases.kind',
  'agent_update_campaigns.status',
  'agent_update_targets.status',
  'agents.example',
  'ai_action_request.kind',
  'ai_action_request.status',
  'audit_log.outcome',
  'audit_log.source_ip',
  'command_results.status',
  'console.example',
  'deployment_targets.status',
  'deployments.kind',
  'deployments.status',
  'exemple.fr',
  'instance_audit_log.source_ip',
  'ip_allowlist_entries.cidr',
  'machine_groups.consent_mode',
  'machine_help_requests.close_reason',
  'machine_help_requests.origin',
  'machines.group_id',
  'machines.public_key',
  'machines.status',
  'package_versions.kind',
  'recording.close_timeout',
  'recording.flush_interval',
  'recording.queue_bytes',
  'retention.rs',
  'rmm.agent_download_links',
  'rmm.ai_action_request',
  'rmm.audit_log',
  'rmm.command_jobs',
  'rmm.deployments',
  'rmm.example',
  'rmm.instance_audit_log',
  'rmm.terminal_recordings',
  'setup.msi',
  'usage.rs',
])

function serverSources(): string[] {
  return readdirSync(CRATES)
    .filter((crate) => crate === 'server' || crate.startsWith('server-'))
    .flatMap((crate) => {
      const src = join(CRATES, crate, 'src')
      return readdirSync(src, { recursive: true, encoding: 'utf8' })
        .filter((name) => name.endsWith('.rs') && !/(^|[/_])tests(\.rs$|\/)/.test(name))
        .map((name) => join(src, name))
    })
}

/** Actions relevées dans les sources, modules `#[cfg(test)]` de fin de fichier exclus. */
function emittedActions(): string[] {
  const found = new Set<string>()
  for (const file of serverSources()) {
    const code = readFileSync(file, 'utf8').split(/^#\[cfg\(test\)\]\r?\nmod \w+ \{/m)[0]!
    for (const match of code.matchAll(/"([a-z_]+(?:\.[a-z_]+)+)"/g)) {
      if (!NOT_ACTIONS.has(match[1]!)) found.add(match[1]!)
    }
  }
  return [...found].sort()
}

type Tree = { [key: string]: string | Tree }
const load = (code: string): Tree => JSON.parse(readFileSync(new URL(`../../i18n/locales/${code}.json`, import.meta.url), 'utf8')) as Tree
function has(tree: Tree, key: string): boolean {
  let node: string | Tree | undefined = tree
  for (const part of key.split('.')) {
    if (typeof node !== 'object' || node === null) return false
    node = node[part]
  }
  return typeof node === 'string' && node.trim() !== ''
}

describe('libellés des événements d’audit', () => {
  const actions = emittedActions()

  it('relève les actions des crates serveur, littérales ou indirectes', () => {
    // Témoins de chaque forme : appel direct, table du relais, `match`, constante, variable.
    expect(actions).toEqual(expect.arrayContaining(['desktop.consent', 'desktop.open', 'file.upload', 'instance.backup', 'file.mkdir']))
  })

  it.each(['fr', 'en'])('%s : chaque action a son libellé', (code) => {
    const tree = load(code)
    expect(actions.filter((a) => !has(tree, `audit.actions.${a}`))).toEqual([])
    // Émise par la console, pas par les crates : écriture refusée sous l'identité d'un membre (#72).
    expect(has(tree, `audit.actions.${IMPERSONATION_REFUSAL_ACTION}`)).toBe(true)
  })
})
