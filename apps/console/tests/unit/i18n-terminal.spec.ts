// Clés construites du terminal (raisons de fin, erreurs d'ouverture, états) et des onglets du détail
// d'appareil : présentes en français et en anglais. Les clés littérales sont couvertes par i18n.spec.ts.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { END_REASONS, OPEN_ERROR_KEYS } from '../../app/utils/terminal-session'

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
  ...END_REASONS.map((r) => `terminal.end.${r}`),
  'terminal.end.exitedCode',
  ...OPEN_ERROR_KEYS.map((k) => `terminal.errors.${k}`),
  ...['opening', 'live', 'ended'].map((s) => `terminal.status.${s}`),
  ...['general', 'software', 'desktop', 'terminal', 'files', 'scripts', 'events'].map((k) => `devices.tabs.${k}`),
]

describe('clés construites du terminal et des onglets', () => {
  it.each(['fr', 'en'])('%s', (code) => {
    const tree = load(code)
    expect(keys.filter((k) => !has(tree, k))).toEqual([])
  })
})
