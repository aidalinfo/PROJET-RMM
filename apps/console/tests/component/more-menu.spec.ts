// Menu « ⋯ » commun (#125, arbitrage 5) avec les vrais composants de Nuxt UI : menu flottant au bureau,
// panneau qui s'ouvre depuis le bas sous 640 px ; une entrée choisie dans le panneau appelle son action
// et referme le panneau.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import RmmMoreMenu from '~/components/RmmMoreMenu.vue'

import { mount, resetApp, waitFor } from './helpers'

const original = window.matchMedia

function setPhone(phone: boolean) {
  window.matchMedia = ((query: string) => ({
    matches: phone && query === '(max-width: 639.98px)',
    media: query,
    onchange: null,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia
}

beforeEach(resetApp)
afterEach(() => {
  window.matchMedia = original
})

describe('RmmMoreMenu', () => {
  it('au bureau : menu flottant', async () => {
    setPhone(false)
    const w = await mount(RmmMoreMenu, { props: { items: [{ label: 'Exporter', onSelect: () => {} }] } })
    await waitFor(() => w.find('[data-test="more-actions"]').exists())
    expect(w.get('[data-test="more-actions"]').attributes('data-menu')).toBe('dropdown')
    expect(w.findComponent({ name: 'DropdownMenu' }).exists() || w.findComponent({ name: 'UDropdownMenu' }).exists()).toBe(true)
  })

  it('sous 640 px : panneau depuis le bas ; une entrée appelle son action et referme le panneau', async () => {
    setPhone(true)
    let chosen = ''
    const items = [
      { label: 'Exporter', test: 'item-export', onSelect: () => (chosen = 'export') },
      { label: 'Supprimer', test: 'item-delete', danger: true, onSelect: () => (chosen = 'delete') },
    ]
    const w = await mount(RmmMoreMenu, { props: { items } })
    await waitFor(() => w.find('[data-test="more-actions"]').attributes('data-menu') === 'sheet')
    await w.get('[data-test="more-actions"]').trigger('click')
    await waitFor(() => !!document.body.querySelector('[data-test="more-actions-sheet"]'))
    const remove = document.body.querySelector<HTMLButtonElement>('[data-test="item-delete"]')
    expect(remove?.className).toContain('text-(--err)')
    remove?.click()
    expect(chosen).toBe('delete')
    await waitFor(() => w.get('[data-test="more-actions"]').attributes('aria-expanded') === 'false')
  })
})
