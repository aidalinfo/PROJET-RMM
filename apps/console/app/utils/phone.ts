// Largeur « téléphone » de la console : sous 640 px, comme les fiches (`assets/css/list.css`) et les
// variantes `max-sm:` de Tailwind.
import { onBeforeUnmount, onMounted, ref, type Ref } from 'vue'

export const PHONE_QUERY = '(max-width: 639.98px)'

/** Vrai sous 640 px ; suit le redimensionnement. Faux au rendu serveur et sans `matchMedia`. */
export function usePhone(): Ref<boolean> {
  const phone = ref(false)
  let media: MediaQueryList | null = null
  const update = () => {
    phone.value = media?.matches ?? false
  }
  onMounted(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return
    media = window.matchMedia(PHONE_QUERY)
    update()
    media.addEventListener('change', update)
  })
  onBeforeUnmount(() => media?.removeEventListener('change', update))
  return phone
}
