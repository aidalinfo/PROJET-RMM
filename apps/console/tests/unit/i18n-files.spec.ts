// Clés construites de l'onglet Fichiers (causes d'échec, phases, actions) : présentes en français et en
// anglais. Les clés littérales sont couvertes par i18n.spec.ts.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { FILES_ERROR_KEYS } from '../../app/utils/file-transfer'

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
  ...FILES_ERROR_KEYS.map((k) => `files.errors.${k}`),
  ...['hashing', 'transferring', 'verifying'].map((p) => `files.transfers.phase.${p}`),
  ...['newFolder', 'upload', 'download', 'delete'].map((a) => `files.actions.${a}`),
  ...['b', 'kb', 'mb', 'gb', 'tb'].map((u) => `files.units.${u}`),
]

describe('clés construites de l’onglet Fichiers', () => {
  it.each(['fr', 'en'])('%s', (code) => {
    const tree = load(code)
    expect(keys.filter((k) => !has(tree, k))).toEqual([])
  })
})
