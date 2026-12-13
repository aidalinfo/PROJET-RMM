// Version téléphone, lot 4 de la refonte PALMI (#125, #166 § 6) : cibles de 44 px au doigt sous 960 px et
// commandes masquées au téléphone qui le sont vraiment. Vérifié sur les sources : la mise en page réelle
// (aucun défilement horizontal à 390 px, aucune commande sous 44 px) est mesurée par l'outil de captures
// (tools/console-captures, `rapport.txt`).
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const APP = fileURLToPath(new URL('../../app/', import.meta.url))
const source = (path: string) => readFileSync(join(APP, path), 'utf8')

function vueFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    return statSync(path).isDirectory() ? vueFiles(path) : path.endsWith('.vue') ? [path] : []
  })
}

/** Bloc `@media (max-width: 959.98px) { … }` de main.css qui porte les cibles au doigt. */
function touchBlock(): string {
  const css = source('assets/css/main.css')
  const start = css.indexOf('@media (max-width: 959.98px) {\n  .rmm-btn')
  expect(start).toBeGreaterThan(-1)
  return css.slice(start, css.indexOf('\n}\n', start))
}

describe('cibles de 44 px sous 960 px', () => {
  it('un bouton fait au moins 44 × 44 px, même réduit par un utilitaire', () => {
    const block = touchBlock()
    expect(block).toMatch(/\.rmm-btn \{\s*min-height: 44px;\s*min-width: 44px;\s*\}/)
  })

  it('une liste déroulante fait au moins 44 px', () => {
    expect(touchBlock()).toMatch(/select\.rmm-input \{\s*min-height: 44px;\s*\}/)
  })

  it('les actions de ligne (« ⋯ », ouvrir, révoquer) passent de 32 à 44 px sous 960 px', () => {
    // Bouton ou déclencheur de menu de 32 px sans sa variante de 44 px : la fiche (list.css) ne couvre que
    // le téléphone, la grille de 640 à 959 px garde la taille du bureau.
    const offenders = vueFiles(APP).flatMap((file) =>
      [...readFileSync(file, 'utf8').matchAll(/(?:<button\b[^>]*?\sclass|trigger-class)="([^"]*)"/g)]
        .filter((m) => /(?:^|\s)size-8(?:\s|$)/.test(m[1]!))
        .map((m) => `${relative(APP, file)} : ${m[1]}`),
    )
    expect(offenders).toEqual([])
    expect(source('pages/maintenance-windows/index.vue')).toContain('trigger-class="size-11 min-[960px]:size-8')
    expect(source('pages/devices/enrollment.vue')).toContain('rmm-list__actions size-11 min-[960px]:size-8')
  })

  it('les entrées du menu flottant « ⋯ » font 44 px sous 960 px', () => {
    expect(source('components/RmmMoreMenu.vue')).toContain(`:ui="{ item: 'max-[959.98px]:min-h-11' }"`)
  })

  it('la case à cocher garde 18 px dessinés et offre 44 px d’appui (18 + 2 × 13)', () => {
    const block = touchBlock()
    expect(block).toMatch(/\.rmm-checkbox \{\s*position: relative;\s*\}/)
    expect(block).toMatch(/\.rmm-checkbox::before \{\s*content: '';\s*position: absolute;\s*inset: -13px;\s*\}/)
    const checkbox = source('components/RmmCheckbox.vue')
    expect(checkbox).toContain('class="rmm-checkbox size-[18px]')
  })

  it('aucune commande de la console sous 44 px sous 960 px', () => {
    // Bouton, lien, liste déroulante ou déclencheur « ⋯ » d'une hauteur de 20 à 43 px : permis seulement à
    // partir de 960 px (`h-11 min-[960px]:h-8`). Exemptés : `rmm-btn` et `rmm-input` (min-height de main.css)
    // et `rmm-touch` (zone d'appui de 44 px autour d'une petite icône).
    const small = /(?<![\w:[\]-])(?:h|size)-(?:5|6|7|8|9|10|\[(?:2\d|3\d|4[0-3])px\])(?![\w-])/
    const offenders = vueFiles(APP).flatMap((file) =>
      [...readFileSync(file, 'utf8').matchAll(/<(?:button|NuxtLink|a|select|summary|RmmMoreMenu)\b[^>]*?>/gs)].flatMap((tag) =>
        [...tag[0].matchAll(/\s(?:class|trigger-class)="([^"]*)"/g)]
          .map((m) => m[1]!)
          .filter((c) => small.test(c) && !/\brmm-(?:btn|input|touch)\b/.test(c) && !c.includes('min-[960px]:'))
          .map((c) => `${relative(APP, file)} : ${c}`),
      ),
    )
    expect(offenders).toEqual([])
  })

  it('un petit bouton-icône (`rmm-touch`) offre une zone d’appui de 44 px centrée', () => {
    const block = touchBlock()
    expect(block).toMatch(/\.rmm-touch::before \{\s*content: '';\s*position: absolute;\s*top: 50%;\s*left: 50%;\s*width: 44px;\s*height: 44px;/)
    expect(source('components/MachinePicker.vue')).toContain('class="rmm-touch size-5')
  })

  it('Appareils : filtres d’état, vue liste ou grille et actions de sélection à 44 px sous 960 px', () => {
    const page = source('pages/devices/index.vue')
    const controls = [...page.matchAll(/<(?:button|NuxtLink)\b[^>]*?\sclass="([^"]*)"/g)].map((m) => m[1]!)
    expect(controls.length).toBeGreaterThan(5)
    // Une hauteur de 28 à 36 px n'est permise qu'à partir de 960 px.
    const small = /(?<![\w:[\]-])(?:h|w|size)-(?:7|8|9|\[(?:2[89]|3\d)px\])(?![\w-])/
    expect(controls.filter((c) => small.test(c))).toEqual([])
    expect(page).toContain('h-11 min-[960px]:h-8 px-3')
    expect(page).toContain('size-11 min-[960px]:w-[34px] min-[960px]:h-8')
    expect(page.match(/h-11 min-\[960px\]:h-\[34px\]/g)?.length).toBe(5)
  })
})

describe('commandes masquées au téléphone', () => {
  it('un `rmm-btn` masqué par une variante l’est avec `!` (la classe est hors couche et gagne sur l’utilitaire)', () => {
    const offenders = vueFiles(APP).flatMap((file) =>
      [...readFileSync(file, 'utf8').matchAll(/class="([^"]*\brmm-btn\b[^"]*)"/g)]
        .filter((m) => /(?:^|\s)[\w[\].-]+:hidden(?:\s|$)/.test(m[1]!))
        .map((m) => `${relative(APP, file)} : ${m[1]}`),
    )
    expect(offenders).toEqual([])
  })

  it('Enrôlement : « Ajouter un téléphone Android » passe dans « ⋯ » au téléphone', () => {
    const page = source('pages/devices/enrollment.vue')
    expect(page).toContain('class="rmm-btn max-sm:hidden!" data-test="add-android"')
    expect(page).toContain("test: 'more-add-android'")
  })
})
