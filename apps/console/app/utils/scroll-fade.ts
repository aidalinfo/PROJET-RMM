// Fondu sur le bord d'une barre qui défile (onglets au téléphone, recette du 8/12, #125, point 9) : un
// fondu n'apparaît que du côté où il reste du contenu caché, pour signaler qu'on peut faire défiler. Le
// rendu est dans main.css (`.rmm-scroll-fade`, masque piloté par `data-fade-start` / `data-fade-end`).
import type { Directive } from 'vue'

/** Côtés qui débordent, à 1 px près (arrondis du défilement fractionnaire). */
export function fadeEdges(scrollLeft: number, clientWidth: number, scrollWidth: number): { start: boolean; end: boolean } {
  return { start: scrollLeft > 1, end: scrollLeft + clientWidth < scrollWidth - 1 }
}

interface FadeState {
  update: () => void
  observer: ResizeObserver | null
}

const states = new WeakMap<HTMLElement, FadeState>()

function apply(el: HTMLElement) {
  const { start, end } = fadeEdges(el.scrollLeft, el.clientWidth, el.scrollWidth)
  el.toggleAttribute('data-fade-start', start)
  el.toggleAttribute('data-fade-end', end)
}

/** `v-scroll-fade` : pose la classe et tient les attributs à jour au défilement et au redimensionnement. */
export const vScrollFade: Directive<HTMLElement> = {
  mounted(el) {
    el.classList.add('rmm-scroll-fade')
    const update = () => apply(el)
    el.addEventListener('scroll', update, { passive: true })
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(update)
    observer?.observe(el)
    states.set(el, { update, observer })
    update()
  },
  updated(el) {
    apply(el)
  },
  unmounted(el) {
    const state = states.get(el)
    if (!state) return
    el.removeEventListener('scroll', state.update)
    state.observer?.disconnect()
    states.delete(el)
  },
}
