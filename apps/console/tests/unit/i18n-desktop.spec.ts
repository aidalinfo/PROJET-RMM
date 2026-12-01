// Clés construites du bureau distant (raisons de fin, erreurs d'ouverture, états, encodeurs, qualité) :
// présentes en français et en anglais. Les clés littérales sont couvertes par i18n.spec.ts.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { MOBILE_ACTIONS, QUALITY_PRESETS } from '../../app/utils/desktop-frames'
import { DISPLAY_CAUSES, END_REASONS, OPEN_ERROR_KEYS } from '../../app/utils/terminal-session'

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
  ...END_REASONS.map((r) => `desktop.end.${r}`),
  ...[...DISPLAY_CAUSES, 'other'].map((c) => `desktop.displayCauses.${c}`),
  ...OPEN_ERROR_KEYS.map((k) => `desktop.errors.${k}`),
  ...['opening', 'consent', 'waitingImage', 'live', 'ended'].map((s) => `desktop.status.${s}`),
  ...['h264Hardware', 'h264Software', 'jpeg'].map((k) => `desktop.encoder.${k}`),
  ...Object.keys(QUALITY_PRESETS).map((q) => `desktop.quality.${q}`),
  ...MOBILE_ACTIONS.map((a) => `desktop.android.actions.${a}`),
  ...['consentDenied', 'consentTimeout'].map((r) => `desktop.android.end.${r}`),
  ...['wifi', 'cellular', 'ethernet', 'none'].map((n) => `devices.mobile.networks.${n}`),
]

describe('clés construites du bureau distant', () => {
  it.each(['fr', 'en'])('%s', (code) => {
    const tree = load(code)
    expect(keys.filter((k) => !has(tree, k))).toEqual([])
  })
})
