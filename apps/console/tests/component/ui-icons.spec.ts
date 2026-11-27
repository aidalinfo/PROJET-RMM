// Configuration d'application RÉELLE de la console (Nuxt chargé) : les icônes de Nuxt UI fusionnées à
// l'exécution sont celles de app/app.config.ts (material-symbols), plus aucune de la collection
// `lucide`, non installée (tests/unit/ui-icons.spec.ts vérifie la couverture et l'existence des noms).
import { describe, expect, it } from 'vitest'

describe('icônes de Nuxt UI à l’exécution', () => {
  it('useAppConfig().ui.icons ne cite que material-symbols', () => {
    const icons = (useAppConfig().ui as { icons: Record<string, string> }).icons
    expect(Object.keys(icons).length).toBeGreaterThan(30)
    expect(icons.close).toBe('i-material-symbols-close-rounded')
    expect(icons.chevronDown).toBe('i-material-symbols-keyboard-arrow-down-rounded')
    expect(Object.values(icons).filter((icon) => !icon.startsWith('i-material-symbols-'))).toEqual([])
  })
})
