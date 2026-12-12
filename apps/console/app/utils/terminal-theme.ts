// Thème xterm.js du terminal et de la relecture des sessions enregistrées, lu dans les jetons de
// app/assets/css/main.css (`--term-*`, `--ansi-*`, brandbook PALMI v0.2.1, `terminal.ansi`) : aucune
// couleur n'est écrite ici. Le fond reste transparent, c'est celui du bloc (`--term-bg`), qui suit le thème.

/** Clés de couleur ANSI de xterm.js et jeton CSS correspondant. */
export const ANSI_TOKENS = {
  black: '--ansi-black',
  red: '--ansi-red',
  green: '--ansi-green',
  yellow: '--ansi-yellow',
  blue: '--ansi-blue',
  magenta: '--ansi-magenta',
  cyan: '--ansi-cyan',
  white: '--ansi-white',
  brightBlack: '--ansi-bright-black',
  brightRed: '--ansi-bright-red',
  brightGreen: '--ansi-bright-green',
  brightYellow: '--ansi-bright-yellow',
  brightBlue: '--ansi-bright-blue',
  brightMagenta: '--ansi-bright-magenta',
  brightCyan: '--ansi-bright-cyan',
  brightWhite: '--ansi-bright-white',
} as const

export type TerminalTheme = Record<keyof typeof ANSI_TOKENS, string> & {
  background: string
  foreground: string
  cursor: string
  cursorAccent: string
  selectionBackground: string
}

/** Thème xterm à partir d'un lecteur de variables CSS (`getComputedStyle(...).getPropertyValue`). */
export function terminalTheme(read: (name: string) => string): TerminalTheme {
  const v = (name: string) => read(name).trim()
  const ansi = Object.fromEntries(Object.entries(ANSI_TOKENS).map(([key, token]) => [key, v(token)])) as Record<
    keyof typeof ANSI_TOKENS,
    string
  >
  return {
    ...ansi,
    background: '#00000000',
    foreground: v('--term-text'),
    cursor: v('--term-accent'),
    cursorAccent: v('--term-bg'),
    // Sélection : surface-2 du thème sombre, opaque (xterm la mélange lui-même au texte).
    selectionBackground: v('--term-surface-2'),
  }
}

/** Thème xterm lu sur la racine du document (côté navigateur seulement). */
export function documentTerminalTheme(): TerminalTheme {
  const style = getComputedStyle(document.documentElement)
  return terminalTheme((name) => style.getPropertyValue(name))
}
