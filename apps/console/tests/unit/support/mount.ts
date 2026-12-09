// Montage des composants de la console hors de Nuxt : vue-i18n avec les vrais fichiers de langue
// (une clé absente est relevée), client de l'API injecté, composants de Nuxt remplacés par des doublures.
import { flushPromises, mount } from '@vue/test-utils'
import { type Component, defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'

import { RMM_CLIENT_KEY } from '../../../app/utils/rmm-client'
import en from '../../../i18n/locales/en.json'
import fr from '../../../i18n/locales/fr.json'
import type { FakeApi } from './fake-api'

// Fichiers de langue importés par Vite (l'environnement happy-dom n'a pas d'URL `file:` pour les lire).
const messages = { fr, en }

/** Clés demandées absentes des fichiers de langue (remplie par chaque montage). */
export const missingKeys: string[] = []

const NuxtLinkStub = defineComponent({
  name: 'NuxtLink',
  props: { to: { type: String, required: true } },
  setup(props, { slots }) {
    return () => h('a', { href: props.to }, slots.default?.())
  },
})

/** Boîte de dialogue simplifiée : contenu rendu quand elle est ouverte, bouton principal testable. */
const RmmModalStub = defineComponent({
  name: 'RmmModal',
  props: { open: Boolean, title: String, primaryLabel: String, primaryDisabled: Boolean, description: String },
  emits: ['primary', 'update:open'],
  setup(props, { slots, emit }) {
    return () =>
      props.open
        ? h('div', { 'data-test': 'modal' }, [
            h('h2', props.title),
            props.description ? h('p', props.description) : null,
            slots.default?.(),
            h('button', { 'data-test': 'modal-primary', disabled: props.primaryDisabled, onClick: () => emit('primary') }, props.primaryLabel),
          ])
        : null
  },
})

/**
 * Menu « ⋯ » (RmmMoreMenu) sans Nuxt UI : le déclencheur, puis les entrées en boutons toujours rendus
 * (`data-test` de l'entrée), pour qu'un test les choisisse sans ouvrir de menu flottant.
 */
const RmmMoreMenuStub = defineComponent({
  name: 'RmmMoreMenu',
  props: { items: { type: Array, required: true }, label: String, test: { type: String, default: 'more-actions' }, triggerClass: String },
  setup(props) {
    type Item = { label: string; test?: string; disabled?: boolean; danger?: boolean; onSelect?: () => void }
    return () =>
      h('div', { 'data-test': `${props.test}-menu` }, [
        h('button', { type: 'button', 'data-test': props.test, 'aria-label': props.label ?? 'Plus d’actions', class: props.triggerClass }),
        ...(props.items as Item[]).map((i) =>
          h('button', { type: 'button', 'data-test': i.test, 'data-menu-item': i.label, 'data-danger': i.danger ? 'true' : undefined, disabled: i.disabled, onClick: () => i.onSelect?.() }, i.label),
        ),
      ])
  },
})

export function mountWith(component: Component, api: FakeApi, props: Record<string, unknown> = {}, locale: 'fr' | 'en' = 'fr') {
  const i18n = createI18n({
    legacy: false,
    locale,
    fallbackLocale: false,
    messages,
    missingWarn: false,
    fallbackWarn: false,
    missing: (_locale, key) => {
      missingKeys.push(key)
      return key
    },
  })
  return mount(component, {
    props,
    attachTo: document.body,
    global: {
      plugins: [i18n],
      provide: { [RMM_CLIENT_KEY as symbol]: api.client },
      stubs: { RmmIcon: true, UIcon: true, NuxtLink: NuxtLinkStub, RmmModal: RmmModalStub, RmmMoreMenu: RmmMoreMenuStub },
    },
  })
}

/** Laisse passer les promesses et les minuteries courtes (recherche différée). */
export async function settle(rounds = 6) {
  for (let i = 0; i < rounds; i++) {
    await flushPromises()
    await new Promise((resolve) => setTimeout(resolve, 0))
  }
}
