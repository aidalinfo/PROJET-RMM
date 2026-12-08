// @vitest-environment happy-dom
// Arbitrages du brandbook du 8 décembre 2026 : initiales dans RmmAvatar, à 40 % du diamètre et hors de
// l'échelle de texte (#121) ; bouton-icône standard `rmm-icon-btn`, 38 px au bureau et 44 px de zone
// tactile sous 960 px (#128).
import { readFileSync } from 'node:fs'

import { afterEach, describe, expect, it } from 'vitest'

import RmmAvatar from '../../app/components/RmmAvatar.vue'
import { fakeApi } from './support/fake-api'
import { mountWith } from './support/mount'

// happy-dom : pas d'URL `file:` pour import.meta.url, chemins lus depuis la racine de la console.
const root = `${process.cwd()}/`
const mainCss = readFileSync(`${root}app/assets/css/main.css`, 'utf8')

afterEach(() => {
  document.body.innerHTML = ''
  document.head.querySelector('style[data-test="icon-btn"]')?.remove()
})

describe('RmmAvatar', () => {
  it.each([
    [64, '26px'],
    [34, '14px'],
    [56, '22px'],
  ])('diamètre %i px : initiales à %s', (size, font) => {
    const w = mountWith(RmmAvatar, fakeApi([]), { size })
    const el = w.get('[data-test="avatar"]').element as HTMLElement
    expect(el.style.width).toBe(`${size}px`)
    expect(el.style.height).toBe(`${size}px`)
    expect(el.style.fontSize).toBe(font)
  })

  it('les pages Profil et Organisation passent par le composant, sans taille écrite à la main', () => {
    for (const page of ['app/pages/settings/profile.vue', 'app/pages/settings/organization.vue']) {
      const source = readFileSync(`${root}${page}`, 'utf8')
      expect(source).toContain('<RmmAvatar :size="64"')
      expect(source).not.toMatch(/text-\[\d+px\]/)
    }
  })
})

describe('bouton-icône standard', () => {
  function inject() {
    const style = document.createElement('style')
    style.dataset.test = 'icon-btn'
    const tokens = [...mainCss.matchAll(/--icon-btn(?:-touch)?: [^;]+;/g)].map((m) => m[0]).join(' ')
    const rules = mainCss.slice(mainCss.indexOf('.rmm-icon-btn {'), mainCss.indexOf('/* Ligne dense'))
    style.textContent = `:root { ${tokens} }\n${rules}`
    document.head.appendChild(style)
  }
  function setWidth(width: number) {
    ;(window as unknown as { happyDOM: { setViewport(v: { width: number; height: number }): void } }).happyDOM.setViewport({ width, height: 800 })
  }

  it('38 px au bureau, 44 px sous 960 px, sans imposer d’affichage', () => {
    inject()
    // happy-dom garde le style calculé d'un élément : un bouton neuf après chaque changement de largeur.
    function button(width: number): HTMLElement {
      setWidth(width)
      const el = document.createElement('button')
      el.className = 'rmm-icon-btn'
      document.body.appendChild(el)
      return el
    }
    const desk = getComputedStyle(button(1280))
    expect([desk.width, desk.height]).toEqual(['38px', '38px'])
    const phone = getComputedStyle(button(375))
    expect([phone.width, phone.height]).toEqual(['44px', '44px'])
    // Hors couche, un `display` écraserait le `hidden` de l'appelant (bouton Fermer du tiroir au bureau).
    expect(rulesOf('.rmm-icon-btn')).not.toMatch(/display/)
  })

  it('la coque l’utilise : déconnexion, thème et fermeture du tiroir', () => {
    const layout = readFileSync(`${root}app/layouts/default.vue`, 'utf8')
    expect(layout.match(/class="rmm-icon-btn /g)).toHaveLength(2)
    expect(readFileSync(`${root}app/components/SidebarDrawer.vue`, 'utf8')).toContain('rmm-icon-btn')
  })
})

function rulesOf(selector: string): string {
  const start = mainCss.indexOf(`${selector} {`)
  return mainCss.slice(start, mainCss.indexOf('}', start))
}
