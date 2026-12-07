// Lot 1, critère 4, pour les écrans du parc : chaque clé construite à partir d'une énumération de l'API
// existe dans les deux langues (les clés littérales sont vérifiées par i18n.spec.ts).
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { API_ERROR_CODES } from '../../app/utils/api-errors'
import { AUDIT_FAMILIES, AUDIT_OUTCOMES, AUDIT_TARGET_KINDS } from '../../app/utils/audit-query'
import { OS_FAMILIES } from '../../app/utils/device-query'
import { parseCidr } from '../../app/utils/ip-allowlist'

type Tree = { [key: string]: string | Tree }
const root = new URL('../../', import.meta.url).pathname
const load = (code: string): Tree => JSON.parse(readFileSync(join(root, 'i18n/locales', `${code}.json`), 'utf8')) as Tree

function has(tree: Tree, key: string): boolean {
  let node: string | Tree | undefined = tree
  for (const part of key.split('.')) {
    if (typeof node !== 'object' || node === null) return false
    node = node[part]
  }
  return typeof node === 'string' && node.trim() !== ''
}

const STATUSES = ['online', 'offline', 'disabled']
const CONSENT = ['prompt', 'notify', 'none']
const TOKEN_STATES = ['active', 'expired', 'exhausted', 'revoked']
const TABS = ['general', 'software', 'desktop', 'terminal', 'files', 'events']
// Actions d'audit écrites par les services Rust (crates/server-*, AuditEvent::new).
const AUDIT_ACTIONS = [
  'machine.enroll', 'machine.disable', 'machine.enable', 'machine.delete', 'machine.move_group', 'machine.transfer_in', 'machine.transfer_out',
  'machine.help_request', 'machine.help_request_close',
  'agent.connect', 'agent.update_status', 'group.create', 'group.update', 'group.delete',
  'enrollment_token.create', 'enrollment_token.revoke', 'enrollment_token.delete',
  'ip_allowlist.add', 'ip_allowlist.update', 'ip_allowlist.delete',
  'command.run', 'command.cancel', 'command.undeliverable', 'script.create', 'script.update', 'script.delete',
  'eventlog.export', 'eventlog.security.read', 'authz.denied', 'operator_ip.denied', 'channel.refused',
  'terminal.open', 'terminal.join', 'terminal.leave', 'terminal.close', 'terminal.recording.read', 'terminal.recording.degraded', 'terminal_recording.update',
  'download_page.update', 'download_page.regenerate', 'download_page.unlock_failed',
  'org_features.update',
]

const dynamic = [
  ...API_ERROR_CODES.map((c) => `parc.errors.${c}`),
  'parc.errors.generic',
  ...STATUSES.map((s) => `devices.status.${s}`),
  ...['all', 'online', 'offline'].map((s) => `devices.filters.${s}`),
  ...OS_FAMILIES.map((o) => `devices.os.${o}`),
  ...TABS.map((t) => `devices.tabs.${t}`),
  // Origine d'une demande d'aide (HelpOriginDto, lot 13).
  ...['home', 'session_end', 'other'].map((o) => `devices.help.origin.${o}`),
  ...['hostname', 'group', 'os', 'agentVersion', 'status', 'lastSeen', 'enrolled'].map((k) => `devices.csv.${k}`),
  ...CONSENT.flatMap((m) => [`groups.consent.${m}`, `groups.consent.help.${m}`, `groups.consent.short.${m}`]),
  ...TOKEN_STATES.map((s) => `enrollment.state.${s}`),
  ...['hour', 'day', 'week', 'month'].map((v) => `enrollment.validity.${v}`),
  ...['empty', 'syntax', 'hostBits'].map((e) => `ipAllowlist.errors.${e}`),
  ...['add', 'delete', 'update'].map((k) => `ipAllowlist.confirm.title.${k}`),
  ...['all', ...AUDIT_FAMILIES].map((f) => `audit.families.${f}`),
  ...AUDIT_OUTCOMES.map((o) => `audit.outcome.${o}`),
  ...AUDIT_TARGET_KINDS.map((k) => `audit.targetKind.${k}`),
  ...['agent', 'system'].map((k) => `audit.actorKind.${k}`),
  ...AUDIT_ACTIONS.map((a) => `audit.actions.${a}`),
  'settings.nav.policies',
]

describe('clés construites des écrans du parc', () => {
  it.each(['fr', 'en'])('%s : toutes présentes', (code) => {
    const tree = load(code)
    expect(dynamic.filter((k) => !has(tree, k))).toEqual([])
  })

  it('chaque erreur de saisie de CIDR a son message', () => {
    for (const input of ['', '10.0.0.1/24', 'x']) {
      const r = parseCidr(input)
      expect(r.ok).toBe(false)
      if (!r.ok) expect(has(load('fr'), `ipAllowlist.errors.${r.error}`)).toBe(true)
    }
  })
})
