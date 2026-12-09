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

// Vocabulaire des transferts (#125, arbitrage de la designeuse) : « Envoyer » vers la machine,
// « Télécharger » depuis la machine ; « Téléverser » n'apparaît nulle part dans la console.
describe('« Envoyer », jamais « Téléverser »', () => {
  it('aucune chaîne française ne dit « téléverser »', () => {
    const raw = readFileSync(new URL('../../i18n/locales/fr.json', import.meta.url), 'utf8')
    expect(raw).not.toMatch(/t[ée]l[ée]vers/i)
  })

  it('la fenêtre et le bouton de l’explorateur, qui accepte plusieurs fichiers', () => {
    const fr = load('fr') as { files: { actions: Tree; upload: Tree } }
    expect(fr.files.actions.upload).toBe('Envoyer des fichiers')
    expect(fr.files.upload.title).toBe('Envoyer des fichiers')
    expect(fr.files.upload.submit).toBe('Envoyer')
    const browser = readFileSync(new URL('../../app/components/FileBrowser.vue', import.meta.url), 'utf8')
    expect(browser).toMatch(/<input type="file" multiple/)
  })
})
