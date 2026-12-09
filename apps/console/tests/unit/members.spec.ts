// Écran « Utilisateurs » : la double authentification d'un membre que le rôle connecté ne voit pas
// (lecteur, technicien : `null`) s'affiche « — », pas « non activée ».
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { accountPill, twoFactorKey, twoFactorState } from '../../app/utils/members'

type Tree = { [key: string]: string | Tree }
const load = (code: string): Tree => JSON.parse(readFileSync(new URL(`../../i18n/locales/${code}.json`, import.meta.url), 'utf8')) as Tree
const lookup = (tree: Tree, key: string): string | undefined => {
  let node: string | Tree | undefined = tree
  for (const part of key.split('.')) node = typeof node === 'object' ? node[part] : undefined
  return typeof node === 'string' ? node : undefined
}

describe('double authentification d’un membre', () => {
  it('activée, non activée, inconnue', () => {
    expect(twoFactorState(true)).toBe('on')
    expect(twoFactorState(false)).toBe('off')
    expect(twoFactorState(null)).toBe('unknown')
    expect(twoFactorState(undefined)).toBe('unknown')
  })

  it.each(['fr', 'en'])('%s : `null` s’affiche « — », jamais comme une 2FA désactivée', (code) => {
    const tree = load(code)
    expect(lookup(tree, twoFactorKey(null))).toBe('—')
    expect(lookup(tree, twoFactorKey(undefined))).toBe('—')
    expect(lookup(tree, twoFactorKey(false))).toBe(lookup(tree, 'users.twoFactor.off'))
    expect(lookup(tree, twoFactorKey(true))).toBe(lookup(tree, 'users.twoFactor.on'))
    expect(lookup(tree, twoFactorKey(null))).not.toBe(lookup(tree, twoFactorKey(false)))
  })
})

describe('état du compte (#125)', () => {
  it('Actif, Invité, Désactivé pour qui gère les membres ; aucune pastille pour un membre', () => {
    expect(accountPill('active', true)).toBe('active')
    expect(accountPill('invited', true)).toBe('invited')
    expect(accountPill('disabled', true)).toBe('disabled')
    expect(accountPill('active', false)).toBeNull()
    expect(accountPill('disabled', false)).toBeNull()
  })
})
