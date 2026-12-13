import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import fr from '../../i18n/locales/fr.json'
import en from '../../i18n/locales/en.json'

const source = (path: string) => readFileSync(fileURLToPath(new URL(`../../app/${path}`, import.meta.url)), 'utf8')

describe('commandes des écrans PALMI', () => {
  it.each(['components/TerminalView.vue', 'components/DesktopView.vue'])('%s : cibles tactiles et bureau', (path) => {
    const toolbar = source(path)
    expect(toolbar).not.toContain('h-[30px]')
    expect(toolbar).not.toContain('size-[30px]')
    expect(toolbar).toContain('h-11 min-[960px]:h-9')
  })

  it('nomme le réglage de révocation des sessions', () => {
    expect(source('pages/settings/security.vue')).toContain(':aria-label="$t(\'settings.security.password.revokeOthers\')"')
  })

  it.each([fr, en])('nomme les cibles des actions destructives', (locale) => {
    expect(locale.maintenance.deleteAction).not.toBe(locale.common.delete)
    expect(locale.scheduledTasks.deleteAction).not.toBe(locale.common.delete)
    expect(locale.scripts.delete).not.toBe(locale.common.delete)
    expect(locale.enrollment.revoke.length).toBeGreaterThan(8)
    expect(locale.files.actions.delete).not.toBe(locale.common.delete)
  })
})
