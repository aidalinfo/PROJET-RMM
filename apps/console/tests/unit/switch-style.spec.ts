// Interrupteurs de la console (#157, spec #166) : la piste éteinte prend `--control-off` (3:1 au moins sur
// la surface, vérifié par theme-contrast.spec.ts) au lieu de `bg-accented` (presque blanc sur blanc), avec une
// bordure appuyée de 1,5 px. L'état se lit à la position du curseur, sans libellé ajouté.
import { beforeAll, describe, expect, it } from 'vitest'

let base = ''

beforeAll(async () => {
  // app.config.ts appelle la fonction globale `defineAppConfig` fournie par Nuxt au chargement.
  ;(globalThis as { defineAppConfig?: (c: unknown) => unknown }).defineAppConfig = (c) => c
  const config = (await import('../../app/app.config')).default as unknown as { ui: { switch?: { slots?: { base?: string } } } }
  base = config.ui.switch?.slots?.base ?? ''
})

describe('interrupteur', () => {
  it('piste éteinte en --control-off, bordure comprise', () => {
    expect(base).toContain('data-[state=unchecked]:bg-(--control-off)')
    expect(base).toContain('data-[state=unchecked]:border-(--control-off)')
  })

  it('bordure appuyée de 1,5 px, au viseur une fois allumé', () => {
    expect(base).toContain('border-[1.5px]')
    expect(base).toContain('data-[state=checked]:border-(--accent)')
  })
})
