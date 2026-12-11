// Thème xterm du terminal et de la relecture (spec #166) : toutes ses couleurs viennent des jetons
// `--term-*` et `--ansi-*` de main.css, aucune n'est écrite dans le composant.
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

import { ANSI_TOKENS, terminalTheme } from '../../app/utils/terminal-theme'

const root = fileURLToPath(new URL('../..', import.meta.url))

describe('thème du terminal', () => {
  it('lit chaque couleur dans son jeton', () => {
    const theme = terminalTheme((name) => ` value(${name}) `)
    for (const [key, token] of Object.entries(ANSI_TOKENS)) {
      expect(theme[key as keyof typeof ANSI_TOKENS]).toBe(`value(${token})`)
    }
    expect(theme.foreground).toBe('value(--term-text)')
    expect(theme.cursor).toBe('value(--term-accent)')
    expect(theme.cursorAccent).toBe('value(--term-bg)')
    expect(theme.selectionBackground).toBe('value(--term-surface-2)')
    expect(theme.background).toBe('#00000000')
  })

  it('couvre les 16 couleurs ANSI, bleu compris', () => {
    expect(Object.keys(ANSI_TOKENS)).toHaveLength(16)
    expect(ANSI_TOKENS.blue).toBe('--ansi-blue')
  })

  it('le terminal et la relecture prennent ce thème', () => {
    for (const file of ['app/components/TerminalView.vue', 'app/pages/terminal-recordings/[id].vue']) {
      expect(readFileSync(join(root, file), 'utf8'), file).toContain('theme: documentTerminalTheme()')
    }
  })
})
