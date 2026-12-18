// @vitest-environment happy-dom
// Onglets qui défilent (#202) : fondu et chevron du côté où des onglets sont cachés, défilement au clic,
// onglet actif amené dans la vue. happy-dom ne calcule aucune mise en page : les mesures sont simulées.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, nextTick } from 'vue'

import ScrollTabs from '../../app/components/ScrollTabs.vue'
import { fakeApi } from './support/fake-api'
import { missingKeys, mountWith } from './support/mount'

beforeEach(() => {
  missingKeys.length = 0
  document.body.innerHTML = ''
})
afterEach(() => {
  expect(missingKeys).toEqual([])
})

const KEYS = ['general', 'desktop', 'terminal', 'files', 'scripts', 'software', 'updates', 'events']

function bar(active = 'general') {
  return defineComponent({
    render: () =>
      h(ScrollTabs, { label: 'Onglets' }, () =>
        KEYS.map((k) => h('a', { 'data-tab': k, 'aria-current': k === active ? 'page' : undefined }, k)),
      ),
  })
}

/** Mesures d'une barre de `client` px qui contient `scroll` px d'onglets ; chaque onglet fait 110 px. */
function measure(el: HTMLElement, client: number, scroll: number) {
  Object.defineProperty(el, 'clientWidth', { configurable: true, value: client })
  Object.defineProperty(el, 'scrollWidth', { configurable: true, value: scroll })
  el.querySelectorAll<HTMLElement>('[data-tab]').forEach((tab, i) => {
    Object.defineProperty(tab, 'offsetLeft', { configurable: true, value: i * 110 })
    Object.defineProperty(tab, 'offsetWidth', { configurable: true, value: 110 })
  })
}

describe('ScrollTabs', () => {
  it('tout tient : ni fondu ni chevron', async () => {
    const w = mountWith(bar(), fakeApi([]))
    const nav = w.get('nav').element as HTMLElement
    measure(nav, 960, 960)
    nav.dispatchEvent(new Event('scroll'))
    await nextTick()
    expect(nav.hasAttribute('data-fade-end')).toBe(false)
    expect(w.find('[data-test="tabs-prev"]').exists()).toBe(false)
    expect(w.find('[data-test="tabs-next"]').exists()).toBe(false)
    expect(nav.getAttribute('aria-label')).toBe('Onglets')
  })

  it('onglets cachés à droite : fondu et chevron « suivant » qui fait défiler', async () => {
    const w = mountWith(bar(), fakeApi([]))
    const nav = w.get('nav').element as HTMLElement
    measure(nav, 600, 880)
    nav.scrollLeft = 0
    nav.dispatchEvent(new Event('scroll'))
    await nextTick()
    expect(nav.classList.contains('rmm-scroll-fade')).toBe(true)
    expect(nav.hasAttribute('data-fade-end')).toBe(true)
    expect(nav.hasAttribute('data-fade-start')).toBe(false)
    expect(w.find('[data-test="tabs-prev"]').exists()).toBe(false)
    const next = w.get('[data-test="tabs-next"]')
    expect(next.attributes('aria-label')).toBe('Faire défiler vers la droite')
    // 44 px au téléphone (zone d'appui), plus étroit au bureau.
    expect(next.classes()).toContain('w-11')

    const scrollBy = vi.fn()
    nav.scrollBy = scrollBy as unknown as HTMLElement['scrollBy']
    await next.trigger('click')
    expect(scrollBy).toHaveBeenCalledWith({ left: 360, behavior: 'smooth' })
    nav.scrollLeft = 280
    nav.dispatchEvent(new Event('scroll'))
    await nextTick()
    expect(w.find('[data-test="tabs-next"]').exists()).toBe(false)
    expect(w.get('[data-test="tabs-prev"]').attributes('aria-label')).toBe('Faire défiler vers la gauche')
  })

  it('onglet actif caché : amené dans la vue à l’arrivée', async () => {
    const w = mountWith(bar('events'), fakeApi([]))
    const nav = w.get('nav').element as HTMLElement
    measure(nav, 600, 880)
    nav.scrollLeft = 0
    ;(w.findComponent(ScrollTabs).vm as unknown as { revealActive: () => void }).revealActive()
    await nextTick()
    // « Journaux » (dernier onglet, 770 à 880 px) entièrement visible, chevron « précédent » affiché.
    expect(nav.scrollLeft + 600).toBeGreaterThanOrEqual(880)
    expect(w.find('[data-test="tabs-prev"]').exists()).toBe(true)
  })
})
