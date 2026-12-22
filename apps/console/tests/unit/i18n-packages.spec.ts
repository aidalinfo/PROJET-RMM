// Clés construites des écrans du lot 5 (valeurs d'énumération du contrat de l'API, sous-entrées de
// navigation, clés choisies par une condition) : présentes en français et en anglais. Les clés
// littérales sont couvertes par i18n.spec.ts.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { AGENT_ERROR_CODES, EVENT_TEXT_KEYS, REASON_KEYS } from '../../app/utils/deployment-events'
import { DEPLOYMENT_EVENT_KINDS, DEPLOYMENT_KINDS, DEPLOYMENT_STATUSES, PACKAGE_KINDS, TARGET_STAGES, TARGET_STATUSES, WEEKDAYS } from '../../app/utils/packages'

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

const keys = [
  ...['packages', 'deployments', 'maintenance'].map((k) => `nav.${k}`),
  'devices.tabs.updates',
  ...['deploy', 'updates'].map((k) => `devices.selection.${k}`),
  ...['packages', 'deployments', 'windows'].map((k) => `packages.tabs.${k}`),
  ...PACKAGE_KINDS.flatMap((k) => [`packages.kinds.${k}`, `packages.kindHelp.${k}`]),
  ...['Msi', 'Exe', 'Linux'].flatMap((k) => [`packages.version.args${k}`, `packages.version.args${k}Placeholder`, `packages.version.args${k}Help`]),
  ...['windows', 'deb', 'rpm'].map((k) => `deployments.form.requirements.${k}`),
  'deployments.form.errors.incompatible',
  ...DEPLOYMENT_KINDS.map((k) => `deployments.kinds.${k}`),
  ...DEPLOYMENT_STATUSES.map((s) => `deployments.status.${s}`),
  ...TARGET_STATUSES.map((s) => `deployments.targetStatus.${s}`),
  ...DEPLOYMENT_EVENT_KINDS.map((k) => `deployments.events.${k}`),
  'deployments.events.unknown',
  ...EVENT_TEXT_KEYS.map((k) => `deployments.eventText.${k}`),
  'deployments.eventText.exitCode',
  ...REASON_KEYS.map((k) => `deployments.reasons.${k}`),
  'deployments.reasons.agentRefused',
  ...[...AGENT_ERROR_CODES, 'other'].map((c) => `deployments.agentErrors.${c}`),
  ...TARGET_STAGES.map((s) => `deployments.stages.${s}`),
  ...WEEKDAYS.flatMap((d) => [`maintenance.days.${d}`, `maintenance.daysShort.${d}`]),
  'maintenance.summary',
  'maintenance.summaryNextDay',
  'maintenance.hours',
  'maintenance.hoursNextDay',
  ...['tooLarge', 'quota', 'busy', 'alreadyUploaded', 'unavailable', 'invalid', 'network'].map((e) => `packages.upload.errors.${e}`),
  'packages.retire.inUsePackage',
  'packages.retire.inUseVersion',
  'packages.edit.inUseVersion',
  ...['package', 'kind', 'settings'].map((k) => `packages.wizard.help.${k}`),
  'maintenance.inUse',
  'updates.errors.agent',
  'updates.errors.agentCode',
  'updates.errors.timeout',
  'deployments.retry.windowDeleted',
  'deployments.detail.windowDeleted',
]

describe('clés construites des écrans paquets, déploiements, fenêtres et correctifs', () => {
  it.each(['fr', 'en'])('%s', (code) => {
    const tree = load(code)
    expect(keys.filter((k) => !has(tree, k))).toEqual([])
  })
})
