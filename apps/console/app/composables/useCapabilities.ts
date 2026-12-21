// Capacités accordées par le rôle dans l'organisation active (`GET /me`). La console s'en sert pour
// masquer ce que le rôle ne permet pas ; le serveur décide seul (CDC §4.3, mécanisme 4).
import type { Schemas } from '@rmm/api-client'
import { inject, ref, watch, type InjectionKey, type Ref } from 'vue'

import { useRmmClient } from '~/utils/rmm-client'

export type Capability = Schemas['CapabilityDto']

/**
 * Organisation active, fournie par la coque (`layouts/default.vue`). Fournie, les capacités sont chargées
 * dès qu'elle est connue (chargement direct d'une page : la session arrive après le premier rendu) et
 * rechargées quand elle change. Sans elle (composant monté seul), un seul chargement.
 */
export const ACTIVE_ORGANIZATION: InjectionKey<Readonly<Ref<string | null>>> = Symbol('rmm-active-organization')

export function useCapabilities() {
  const client = useRmmClient()
  const organization = inject(ACTIVE_ORGANIZATION, null)
  const capabilities = ref<Capability[] | null>(null)
  const roleCapabilities = ref<Capability[] | null>(null)
  const failed = ref(false)
  // Numéro du dernier chargement lancé : la réponse d'un chargement dépassé (organisation changée
  // entre-temps) est ignorée.
  let latest = 0

  async function load() {
    const mine = ++latest
    try {
      const { data, error } = await client.GET('/me')
      if (mine !== latest) return
      failed.value = !!error
      capabilities.value = data?.capabilities ?? []
      roleCapabilities.value = data?.role_capabilities ?? []
    } catch {
      if (mine !== latest) return
      // API injoignable : aucune capacité accordée, l'écran le signale par `failed`.
      failed.value = true
      capabilities.value = []
      roleCapabilities.value = []
    }
  }

  if (organization) {
    watch(
      organization,
      (org) => {
        if (org) {
          void load()
          return
        }
        latest++
        capabilities.value = null
        roleCapabilities.value = null
        failed.value = false
      },
      { immediate: true },
    )
  } else {
    void load()
  }

  function has(capability: Capability): boolean {
    return capabilities.value?.includes(capability) ?? false
  }

  /** Capacité du rôle seul, fonctionnalité coupée ou non : pour arrêter ce qui tourne déjà (ADR 0026, #311). */
  function hasToStop(capability: Capability): boolean {
    return has(capability) || (roleCapabilities.value?.includes(capability) ?? false)
  }

  return { capabilities, failed, has, hasToStop, reload: load }
}
