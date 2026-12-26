// Raccourcis et combinaisons clavier du bureau distant : ce que le navigateur ou le système du
// technicien intercepte avant la page (touche Windows/Cmd, Alt+Tab, Alt+F4, Ctrl+Échap…) part depuis
// un menu, sous forme d'une suite de contrôles `key` (codes physiques `KeyboardEvent.code`, comme le
// clavier). Aucun changement de protocole : les agents Windows, Linux et macOS appliquent déjà ces
// codes, et ignorent ceux qu'ils ne connaissent pas.
//
// Les codes sont des positions physiques : le poste les lit avec sa propre disposition. Une lettre de
// raccourci (Win+R, Ctrl+Z…) est donc résolue selon la disposition du clavier du poste (AZERTY : le
// « Z » est à la place du « W » d'un clavier QWERTY).

/** Famille de système dont le menu reprend les raccourcis (un système inconnu prend ceux de Windows). */
export type KeyboardOs = 'windows' | 'macos' | 'linux'

export function keyboardOs(osFamily: string | null | undefined): KeyboardOs {
  return osFamily === 'macos' || osFamily === 'linux' ? osFamily : 'windows'
}

const NUM_LOCK_DEPENDENT = /^Numpad(\d|Decimal)$/
/** Ce que produit un chiffre du pavé quand le Verr. num est réellement éteint. */
const NUMPAD_NAVIGATION: ReadonlySet<string> = new Set(['Insert', 'Delete', 'Home', 'End', 'PageUp', 'PageDown', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Clear'])

/**
 * État du Verr. num du technicien à joindre à un appui du pavé, ou `undefined` si on ne le connaît
 * pas. Un Mac, ou un clavier sans Verr. num, répond `false` à `getModifierState` tout en tapant des
 * chiffres : « éteint » n'est cru que si la touche produit bien une navigation.
 */
export function numpadNumLock(event: Pick<KeyboardEvent, 'code' | 'key' | 'getModifierState'>): boolean | undefined {
  if (!NUM_LOCK_DEPENDENT.test(event.code)) return undefined
  if (event.getModifierState('NumLock')) return true
  return NUMPAD_NAVIGATION.has(event.key) ? false : undefined
}

export type Modifier = 'ctrl' | 'alt' | 'shift' | 'meta'
/** Ordre d'appui des modificateurs (relâchés dans l'ordre inverse). */
export const MODIFIERS: readonly Modifier[] = ['ctrl', 'alt', 'shift', 'meta']
export const MODIFIER_CODES: Readonly<Record<Modifier, string>> = {
  ctrl: 'ControlLeft',
  alt: 'AltLeft',
  shift: 'ShiftLeft',
  meta: 'MetaLeft',
}

export type KeyboardLayout = 'azerty' | 'qwerty' | 'qwertz'
export const KEYBOARD_LAYOUTS: readonly KeyboardLayout[] = ['azerty', 'qwerty', 'qwertz']

/** Lettres qui ne sont pas à la place qu'elles occupent sur un clavier QWERTY. */
const LAYOUT_LETTERS: Readonly<Record<KeyboardLayout, Readonly<Record<string, string>>>> = {
  qwerty: {},
  azerty: { a: 'KeyQ', q: 'KeyA', z: 'KeyW', w: 'KeyZ', m: 'Semicolon' },
  qwertz: { y: 'KeyZ', z: 'KeyY' },
}

/**
 * Disposition probable du clavier du poste : celle du technicien (lue par `navigator.keyboard`
 * quand le navigateur l'expose, sinon déduite de sa langue), qu'il peut changer dans le menu.
 */
export function detectLayout(layoutMap: { get(code: string): string | undefined } | null, language: string | undefined): KeyboardLayout {
  if (layoutMap) {
    if (layoutMap.get('KeyQ') === 'a') return 'azerty'
    if (layoutMap.get('KeyY') === 'z') return 'qwertz'
    if (layoutMap.get('KeyA') === 'a') return 'qwerty'
  }
  const lang = (language ?? '').toLowerCase()
  if (lang === 'fr-ca') return 'qwerty'
  if (lang.startsWith('fr')) return 'azerty'
  if (lang.startsWith('de')) return 'qwertz'
  return 'qwerty'
}

/** Touche principale d'une combinaison : un code physique, ou une lettre résolue selon la disposition. */
export type ComboKey = { code: string } | { char: string }

export interface Combo {
  modifiers: readonly Modifier[]
  /** Absente : modificateur seul (touche Windows, Super). */
  key?: ComboKey
}

export function keyCode(key: ComboKey, layout: KeyboardLayout): string {
  if ('code' in key) return key.code
  const char = key.char.toLowerCase()
  return LAYOUT_LETTERS[layout][char] ?? `Key${char.toUpperCase()}`
}

export interface KeyStep {
  code: string
  down: boolean
}

/**
 * Suite des appuis d'une combinaison : modificateurs enfoncés dans l'ordre, touche enfoncée puis
 * relâchée, modificateurs relâchés dans l'ordre inverse. Un modificateur déjà maintenu (`held`) n'est
 * ni enfoncé ni relâché : il reste tel quel sur le poste.
 */
export function comboSteps(combo: Combo, layout: KeyboardLayout, held: ReadonlySet<Modifier> = new Set()): KeyStep[] {
  const mods = MODIFIERS.filter((m) => combo.modifiers.includes(m) && !held.has(m)).map((m) => MODIFIER_CODES[m])
  const steps: KeyStep[] = mods.map((code) => ({ code, down: true }))
  if (combo.key) {
    const code = keyCode(combo.key, layout)
    steps.push({ code, down: true }, { code, down: false })
  }
  for (const code of [...mods].reverse()) steps.push({ code, down: false })
  return steps
}

/** Touches nommées (libellé traduit `desktop.keyboard.keys.<code>`). */
export const NAMED_KEYS = [
  'Escape',
  'Tab',
  'Enter',
  'Space',
  'Backspace',
  'Delete',
  'Insert',
  'Home',
  'End',
  'PageUp',
  'PageDown',
  'ArrowUp',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'PrintScreen',
  'Pause',
  'ScrollLock',
  'NumLock',
  'CapsLock',
  'ContextMenu',
  'AudioVolumeMute',
  'AudioVolumeDown',
  'AudioVolumeUp',
  'MediaPlayPause',
  'MediaTrackPrevious',
  'MediaTrackNext',
] as const

const LETTERS = 'abcdefghijklmnopqrstuvwxyz'.split('')
const DIGITS = Array.from({ length: 10 }, (_, i) => `Digit${i}`)
const FUNCTION_KEYS = Array.from({ length: 12 }, (_, i) => `F${i + 1}`)

/** Valeur d'une touche dans le choix de la combinaison personnalisée (`char:a`, `code:F4`). */
export const CUSTOM_KEYS: readonly string[] = [
  ...LETTERS.map((c) => `char:${c}`),
  ...DIGITS.map((c) => `code:${c}`),
  ...FUNCTION_KEYS.map((c) => `code:${c}`),
  ...NAMED_KEYS.map((c) => `code:${c}`),
]

export function parseCustomKey(value: string): ComboKey | null {
  if (!CUSTOM_KEYS.includes(value)) return null
  const [kind, rest] = value.split(':') as [string, string]
  return kind === 'char' ? { char: rest } : { code: rest }
}

type Translate = (key: string) => string

export function keyLabel(key: ComboKey, translate: Translate): string {
  if ('char' in key) return key.char.toUpperCase()
  const digit = /^Digit(\d)$/.exec(key.code)
  if (digit) return digit[1] as string
  if (/^F\d{1,2}$/.test(key.code)) return key.code
  return translate(`desktop.keyboard.keys.${key.code}`)
}

export function modifierLabel(modifier: Modifier, os: KeyboardOs, translate: Translate): string {
  return translate(`desktop.keyboard.modifiers.${os}.${modifier}`)
}

/** Libellé d'une combinaison (« Win + R », « ⌘ + ⇧ + 4 »), dans l'ordre d'appui. */
export function comboLabel(combo: Combo, os: KeyboardOs, translate: Translate): string {
  const parts = MODIFIERS.filter((m) => combo.modifiers.includes(m)).map((m) => modifierLabel(m, os, translate))
  if (combo.key) parts.push(keyLabel(combo.key, translate))
  return parts.join(' + ')
}

export type ShortcutGroup = 'system' | 'windows' | 'editing'
export const SHORTCUT_GROUPS: readonly ShortcutGroup[] = ['system', 'windows', 'editing']

/** Raccourci du menu (libellé traduit `desktop.keyboard.shortcuts.<id>`). */
export interface Shortcut {
  id: string
  combo: Combo
}

const ch = (char: string): ComboKey => ({ char })
const code = (value: string): ComboKey => ({ code: value })

/** Raccourcis d'édition : Ctrl sous Windows et Linux, Cmd sous macOS. */
function editing(os: KeyboardOs): Shortcut[] {
  const primary: Modifier = os === 'macos' ? 'meta' : 'ctrl'
  return [
    { id: 'copy', combo: { modifiers: [primary], key: ch('c') } },
    { id: 'paste', combo: { modifiers: [primary], key: ch('v') } },
    { id: 'cut', combo: { modifiers: [primary], key: ch('x') } },
    { id: 'undo', combo: { modifiers: [primary], key: ch('z') } },
    { id: 'redo', combo: os === 'macos' ? { modifiers: ['meta', 'shift'], key: ch('z') } : { modifiers: ['ctrl'], key: ch('y') } },
    { id: 'selectAll', combo: { modifiers: [primary], key: ch('a') } },
    { id: 'find', combo: { modifiers: [primary], key: ch('f') } },
    { id: 'save', combo: { modifiers: [primary], key: ch('s') } },
    { id: 'refresh', combo: os === 'macos' ? { modifiers: ['meta'], key: ch('r') } : { modifiers: [], key: code('F5') } },
  ]
}

const WINDOWS: Readonly<Record<Exclude<ShortcutGroup, 'editing'>, Shortcut[]>> = {
  system: [
    { id: 'start', combo: { modifiers: ['meta'] } },
    { id: 'run', combo: { modifiers: ['meta'], key: ch('r') } },
    { id: 'explorer', combo: { modifiers: ['meta'], key: ch('e') } },
    { id: 'settings', combo: { modifiers: ['meta'], key: ch('i') } },
    { id: 'quickLink', combo: { modifiers: ['meta'], key: ch('x') } },
    { id: 'taskManager', combo: { modifiers: ['ctrl', 'shift'], key: code('Escape') } },
    { id: 'lock', combo: { modifiers: ['meta'], key: ch('l') } },
    { id: 'screenshotTool', combo: { modifiers: ['shift', 'meta'], key: ch('s') } },
    { id: 'printScreen', combo: { modifiers: [], key: code('PrintScreen') } },
  ],
  windows: [
    { id: 'switchWindow', combo: { modifiers: ['alt'], key: code('Tab') } },
    { id: 'taskView', combo: { modifiers: ['meta'], key: code('Tab') } },
    { id: 'showDesktop', combo: { modifiers: ['meta'], key: ch('d') } },
    { id: 'closeWindow', combo: { modifiers: ['alt'], key: code('F4') } },
    { id: 'maximize', combo: { modifiers: ['meta'], key: code('ArrowUp') } },
    { id: 'minimize', combo: { modifiers: ['meta'], key: code('ArrowDown') } },
    { id: 'snapLeft', combo: { modifiers: ['meta'], key: code('ArrowLeft') } },
    { id: 'snapRight', combo: { modifiers: ['meta'], key: code('ArrowRight') } },
  ],
}

const MACOS: Readonly<Record<Exclude<ShortcutGroup, 'editing'>, Shortcut[]>> = {
  system: [
    { id: 'spotlight', combo: { modifiers: ['meta'], key: code('Space') } },
    { id: 'forceQuit', combo: { modifiers: ['alt', 'meta'], key: code('Escape') } },
    { id: 'lock', combo: { modifiers: ['ctrl', 'meta'], key: ch('q') } },
    { id: 'missionControl', combo: { modifiers: ['ctrl'], key: code('ArrowUp') } },
    { id: 'screenshot', combo: { modifiers: ['shift', 'meta'], key: code('Digit3') } },
    { id: 'screenshotArea', combo: { modifiers: ['shift', 'meta'], key: code('Digit4') } },
    { id: 'screenshotTool', combo: { modifiers: ['shift', 'meta'], key: code('Digit5') } },
  ],
  windows: [
    { id: 'switchApp', combo: { modifiers: ['meta'], key: code('Tab') } },
    { id: 'closeWindow', combo: { modifiers: ['meta'], key: ch('w') } },
    { id: 'quitApp', combo: { modifiers: ['meta'], key: ch('q') } },
    { id: 'minimize', combo: { modifiers: ['meta'], key: ch('m') } },
    { id: 'hideApp', combo: { modifiers: ['meta'], key: ch('h') } },
    { id: 'fullscreenApp', combo: { modifiers: ['ctrl', 'meta'], key: ch('f') } },
  ],
}

const LINUX: Readonly<Record<Exclude<ShortcutGroup, 'editing'>, Shortcut[]>> = {
  system: [
    { id: 'overview', combo: { modifiers: ['meta'] } },
    { id: 'runCommand', combo: { modifiers: ['alt'], key: code('F2') } },
    { id: 'terminal', combo: { modifiers: ['ctrl', 'alt'], key: ch('t') } },
    { id: 'lock', combo: { modifiers: ['meta'], key: ch('l') } },
    { id: 'printScreen', combo: { modifiers: [], key: code('PrintScreen') } },
  ],
  windows: [
    { id: 'switchWindow', combo: { modifiers: ['alt'], key: code('Tab') } },
    { id: 'closeWindow', combo: { modifiers: ['alt'], key: code('F4') } },
    { id: 'showDesktop', combo: { modifiers: ['meta'], key: ch('d') } },
    { id: 'maximize', combo: { modifiers: ['meta'], key: code('ArrowUp') } },
  ],
}

const BY_OS: Readonly<Record<KeyboardOs, Readonly<Record<Exclude<ShortcutGroup, 'editing'>, Shortcut[]>>>> = {
  windows: WINDOWS,
  macos: MACOS,
  linux: LINUX,
}

/** Raccourcis proposés pour un système, par groupe. */
export function shortcutsFor(os: KeyboardOs): { group: ShortcutGroup; items: Shortcut[] }[] {
  return SHORTCUT_GROUPS.map((group) => ({ group, items: group === 'editing' ? editing(os) : BY_OS[os][group] }))
}

/** Tous les identifiants de raccourcis (contrôle des traductions). */
export function allShortcutIds(): string[] {
  const ids = new Set<string>()
  for (const os of ['windows', 'macos', 'linux'] as const) for (const { items } of shortcutsFor(os)) for (const s of items) ids.add(s.id)
  return [...ids]
}
