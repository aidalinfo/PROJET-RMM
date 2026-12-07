// Clés construites des écrans d'exécution, de bibliothèque et de journaux (valeurs d'énumération du
// contrat de l'API) : présentes en français et en anglais. Les clés littérales sont couvertes par
// i18n.spec.ts.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { CONTEXTS, RESULT_STATUSES, SHELLS } from '../../app/utils/execution-state'
import { EVENT_LEVELS, EVENT_LOG_ERROR_KEYS, EVENT_LOGS } from '../../app/utils/event-log-query'
import { CRON_PRESETS } from '../../app/utils/scheduled-tasks'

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
  'nav.executions',
  'nav.eventLogs',
  ...SHELLS.map((s) => `executions.shell.${s}`),
  ...CONTEXTS.flatMap((c) => [`executions.context.${c}`, `executions.context.${c}Help`]),
  ...RESULT_STATUSES.map((s) => `executions.status.${s}`),
  ...['online', 'offline'].map((s) => `executions.machineStatus.${s}`),
  ...['inline', 'library'].map((s) => `executions.launch.sources.${s}`),
  ...['history', 'library', 'scheduled'].map((s) => `executions.tabs.${s}`),
  ...CRON_PRESETS.map((p) => `scheduledTasks.presets.${p.key}`),
  ...['invalid', 'notFound', 'forbidden', 'generic'].map((s) => `executions.errors.${s}`),
  ...['conflict', 'invalid', 'forbidden', 'generic'].map((s) => `scripts.errors.${s}`),
  ...EVENT_LEVELS.map((l) => `events.levels.${l}`),
  ...EVENT_LOGS.map((l) => `events.logs.${l}`),
  ...EVENT_LOG_ERROR_KEYS,
  ...['channelRequired', 'eventIdsInvalid', 'rangeInvalid'].map((p) => `events.filters.problems.${p}`),
  ...['csv', 'json'].map((f) => `events.export.${f}`),
  ...['log', 'provider', 'eventId', 'recordId', 'computer', 'user', 'task', 'keywords'].map((f) => `events.detail.fields.${f}`),
]

describe('clés construites des écrans d’exécution et de journaux', () => {
  it.each(['fr', 'en'])('%s', (code) => {
    const tree = load(code)
    expect(keys.filter((k) => !has(tree, k))).toEqual([])
  })
})
