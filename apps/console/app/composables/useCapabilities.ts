// Capacités accordées par le rôle dans l'organisation active (`GET /me`). La console s'en sert pour
// masquer ce que le rôle ne permet pas ; le serveur décide seul (CDC §4.3, mécanisme 4).
import type { Schemas } from '@rmm/api-client'
import { ref } from 'vue'

import { useRmmClient } from '~/utils/rmm-client'

export type Capability = Schemas['CapabilityDto']

export function useCapabilities() {
  const client = useRmmClient()
  const capabilities = ref<Capability[] | null>(null)
  const failed = ref(false)

  async function load() {
    try {
      const { data, error } = await client.GET('/me')
      failed.value = !!error
      capabilities.value = data?.capabilities ?? []
    } catch {
      // API injoignable : aucune capacité accordée, l'écran le signale par `failed`.
      failed.value = true
      capabilities.value = []
    }
  }

  const ready = load()

  function has(capability: Capability): boolean {
    return capabilities.value?.includes(capability) ?? false
  }

  return { capabilities, failed, has, ready, reload: load }
}
