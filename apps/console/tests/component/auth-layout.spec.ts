// Gabarit de connexion (#129, #166) : formulaire en premier, panneau PALMI à gauche au bureau,
// logo au-dessus du formulaire au téléphone et signature accessible.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { h } from 'vue'

import AuthLayout from '~/layouts/auth.vue'

import { useRuntimeConfig } from '#imports'

import { mount, resetApp, settle } from './helpers'

function setWidth(width: number) {
  ;(window as unknown as { happyDOM: { setViewport(v: { width: number; height: number }): void } }).happyDOM.setViewport({ width, height: 800 })
}

async function mountLayout() {
  const w = await mount(AuthLayout, { slots: { default: () => h('form', { 'data-test': 'form' }) } })
  await settle()
  return w
}

beforeEach(async () => {
  await resetApp()
})
afterEach(async () => {
  await resetApp()
  setWidth(1024)
})

describe('gabarit de connexion', () => {
  it('375 px : panneau masqué, scène 3D non montée, logo avant le formulaire', async () => {
    setWidth(375)
    const w = await mountLayout()
    expect(window.matchMedia('(min-width: 840px)').matches).toBe(false)
    expect(w.find('[data-test="auth-hero"]').exists()).toBe(false)
    expect(w.get('[data-test="auth-panel"]').classes()).toEqual(expect.arrayContaining(['hidden', 'min-[840px]:flex']))
    // Colonne du formulaire : le logo en premier, le formulaire ensuite.
    const column = w.get('[data-test="auth-panel"]').element.previousElementSibling!
    const form = column.querySelector('[data-test="form"]')!
    expect(form).not.toBeNull()
    expect(column.firstElementChild!.contains(form)).toBe(false)
    expect(column.firstElementChild!.compareDocumentPosition(form) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('1 280 px : panneau à gauche et signature accessible au jeton `display`', async () => {
    setWidth(1280)
    const w = await mountLayout()
    const panel = w.get('[data-test="auth-panel"]')
    expect(panel.classes()).toContain('min-[840px]:col-start-1')
    expect(panel.get('.text-display').text()).toContain('Vos infrastructures')
    expect(panel.get('.text-display').attributes('aria-hidden')).toBeUndefined()
    expect(w.find('[data-test="auth-hero"]').exists()).toBe(false)
  })

  // Pages juridiques (#142 à #146) : liens dans le pied seulement si l'URL de base est configurée.
  it('pied : aucun lien juridique sans URL de base configurée', async () => {
    const w = await mountLayout()
    expect(w.find('[data-test="legal-links"]').exists()).toBe(false)
  })

  it('pied : liens juridiques construits depuis l’URL de base configurée', async () => {
    const legal = useRuntimeConfig().public.legal as { baseUrl: string }
    legal.baseUrl = 'https://pages.example.test'
    try {
      const w = await mountLayout()
      const links = w.get('[data-test="auth-footer"]').findAll('[data-test="legal-links"] a')
      expect(links.map((a) => [a.text(), a.attributes('href')])).toEqual([
        ['Mentions légales', 'https://pages.example.test/juridique/mentions-legales.html'],
        ['Confidentialité', 'https://pages.example.test/juridique/confidentialite.html'],
        ['CGU', 'https://pages.example.test/juridique/cgu.html'],
        ['CGV', 'https://pages.example.test/juridique/cgv.html'],
      ])
      expect(links.every((a) => a.attributes('target') === '_blank' && a.attributes('rel') === 'noopener')).toBe(true)
      // Relecture design (#153) : une seule ligne, séparateurs « · » masqués aux lecteurs d’écran.
      const separators = w.get('[data-test="legal-links"]').findAll('[aria-hidden="true"]')
      expect(separators.map((s) => s.text())).toEqual(['·', '·', '·'])
    } finally {
      legal.baseUrl = ''
    }
  })

  // AGPL-3.0 § 13 : la page de connexion offre le source à la personne qui s'y connecte à distance.
  it('pied : lien vers le source exact configuré, ou message « non configuré » sans dépôt', async () => {
    const source = useRuntimeConfig().public.source as { repository: string; commit: string; ref: string }
    const saved = { ...source }
    try {
      Object.assign(source, { repository: 'https://git.example.test/org/rmm', commit: 'c'.repeat(40), ref: 'refs/heads/feature' })
      let w = await mountLayout()
      expect(w.get('[data-test="auth-footer"] [data-test="source-code-tree"]').attributes('href')).toBe(`https://git.example.test/org/rmm/tree/${'c'.repeat(40)}`)
      Object.assign(source, { repository: '', commit: '', ref: '' })
      w = await mountLayout()
      const block = w.get('[data-test="auth-footer"] [data-test="source-code"]')
      expect(block.find('a').exists()).toBe(false)
      expect(block.text()).toContain('pas configuré')
    } finally {
      Object.assign(source, saved)
    }
  })
})
