// Raccourcis du bureau distant : suite des appuis d'une combinaison, lettres résolues selon la
// disposition du clavier du poste, disposition détectée, libellés et raccourcis propres à chaque système.
import { describe, expect, it } from 'vitest'

import { validKeyCode } from '../../app/utils/desktop-frames'
import { allShortcutIds, comboLabel, comboSteps, CUSTOM_KEYS, detectLayout, keyboardOs, keyCode, numpadNumLock, parseCustomKey, shortcutsFor } from '../../app/utils/desktop-shortcuts'

const echo = (key: string) => key.split('.').pop() as string

describe('desktop-shortcuts', () => {
  it('joint le Verr. num du technicien aux chiffres du pavé, seulement quand il est connu', () => {
    const numLock = (code: string, key: string, on: boolean) => numpadNumLock({ code, key, getModifierState: (name: string) => name === 'NumLock' && on })
    expect(numLock('Numpad7', '7', true)).toBe(true)
    expect(numLock('NumpadDecimal', ',', true)).toBe(true)
    expect(numLock('Numpad7', 'Home', false)).toBe(false)
    expect(numLock('Numpad5', 'Clear', false)).toBe(false)
    expect(numLock('NumpadDecimal', 'Delete', false)).toBe(false)
    // Mac ou clavier sans Verr. num : « éteint » annoncé, mais la touche tape un chiffre.
    expect(numLock('Numpad7', '7', false)).toBeUndefined()
    expect(numLock('NumpadDecimal', '.', false)).toBeUndefined()
    // Touches dont le sens ne dépend pas du Verr. num.
    for (const code of ['NumpadEnter', 'NumpadAdd', 'NumLock', 'Digit7', 'Home']) expect(numLock(code, 'Home', true), code).toBeUndefined()
  })

  it('appuie les modificateurs dans l’ordre et les relâche dans l’ordre inverse', () => {
    expect(comboSteps({ modifiers: ['shift', 'ctrl'], key: { code: 'Escape' } }, 'qwerty')).toEqual([
      { code: 'ControlLeft', down: true },
      { code: 'ShiftLeft', down: true },
      { code: 'Escape', down: true },
      { code: 'Escape', down: false },
      { code: 'ShiftLeft', down: false },
      { code: 'ControlLeft', down: false },
    ])
    expect(comboSteps({ modifiers: ['meta'] }, 'qwerty')).toEqual([{ code: 'MetaLeft', down: true }, { code: 'MetaLeft', down: false }])
  })

  it('laisse tel quel un modificateur déjà maintenu', () => {
    expect(comboSteps({ modifiers: ['alt'], key: { code: 'Tab' } }, 'qwerty', new Set(['alt']))).toEqual([{ code: 'Tab', down: true }, { code: 'Tab', down: false }])
  })

  it('résout les lettres selon la disposition du poste', () => {
    expect(keyCode({ char: 'r' }, 'azerty')).toBe('KeyR')
    expect(keyCode({ char: 'a' }, 'azerty')).toBe('KeyQ')
    expect(keyCode({ char: 'q' }, 'azerty')).toBe('KeyA')
    expect(keyCode({ char: 'z' }, 'azerty')).toBe('KeyW')
    expect(keyCode({ char: 'm' }, 'azerty')).toBe('Semicolon')
    expect(keyCode({ char: 'z' }, 'qwertz')).toBe('KeyY')
    expect(keyCode({ char: 'z' }, 'qwerty')).toBe('KeyZ')
  })

  it('détecte la disposition par le navigateur, sinon par la langue', () => {
    const map = (entries: Record<string, string>) => ({ get: (code: string) => entries[code] })
    expect(detectLayout(map({ KeyQ: 'a', KeyA: 'q' }), 'en-US')).toBe('azerty')
    expect(detectLayout(map({ KeyY: 'z', KeyA: 'a' }), 'fr-FR')).toBe('qwertz')
    expect(detectLayout(map({ KeyA: 'a', KeyQ: 'q' }), 'fr-FR')).toBe('qwerty')
    expect(detectLayout(null, 'fr-FR')).toBe('azerty')
    expect(detectLayout(null, 'fr-CA')).toBe('qwerty')
    expect(detectLayout(null, 'de-DE')).toBe('qwertz')
    expect(detectLayout(null, undefined)).toBe('qwerty')
  })

  it('choisit les raccourcis du système, Windows par défaut', () => {
    expect(keyboardOs('macos')).toBe('macos')
    expect(keyboardOs('linux')).toBe('linux')
    expect(keyboardOs('windows')).toBe('windows')
    expect(keyboardOs(undefined)).toBe('windows')
    const ids = (os: 'windows' | 'macos' | 'linux') => shortcutsFor(os).flatMap((g) => g.items.map((s) => s.id))
    expect(ids('windows')).toContain('taskManager')
    expect(ids('macos')).toContain('forceQuit')
    expect(ids('linux')).toContain('terminal')
    // Édition : Cmd sur un Mac, Ctrl ailleurs.
    const copy = (os: 'windows' | 'macos') => shortcutsFor(os).find((g) => g.group === 'editing')?.items.find((s) => s.id === 'copy')?.combo.modifiers
    expect(copy('macos')).toEqual(['meta'])
    expect(copy('windows')).toEqual(['ctrl'])
  })

  it('n’émet que des codes acceptés, quelle que soit la disposition', () => {
    for (const os of ['windows', 'macos', 'linux'] as const) {
      for (const layout of ['azerty', 'qwerty', 'qwertz'] as const) {
        for (const { items } of shortcutsFor(os)) for (const s of items) for (const step of comboSteps(s.combo, layout)) expect(validKeyCode(step.code)).toBe(true)
      }
    }
    for (const value of CUSTOM_KEYS) expect(validKeyCode(keyCode(parseCustomKey(value) as NonNullable<ReturnType<typeof parseCustomKey>>, 'azerty'))).toBe(true)
    expect(parseCustomKey('code:Unknown')).toBeNull()
    expect(new Set(allShortcutIds()).size).toBe(allShortcutIds().length)
  })

  it('libelle une combinaison dans l’ordre d’appui', () => {
    expect(comboLabel({ modifiers: ['shift', 'meta'], key: { char: 's' } }, 'windows', echo)).toBe('shift + meta + S')
    expect(comboLabel({ modifiers: ['ctrl'], key: { code: 'Digit3' } }, 'macos', echo)).toBe('ctrl + 3')
    expect(comboLabel({ modifiers: [], key: { code: 'F5' } }, 'linux', echo)).toBe('F5')
  })
})
