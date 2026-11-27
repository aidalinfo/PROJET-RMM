// Noms des machines d'une exécution : les résultats ne portent que `machine_id`, le nom d'hôte est lu
// une fois par machine (`GET /machines/{id}`) et gardé pour l'écran.
import type { Schemas } from '@rmm/api-client'
import { ref } from 'vue'

import { useRmmClient } from '~/utils/rmm-client'

export type Machine = Schemas['MachineDto']

export function useMachines() {
  const client = useRmmClient()
  const machines = ref<Record<string, Machine>>({})
  const missing = ref<string[]>([])

  async function resolve(ids: string[]): Promise<void> {
    const wanted = [...new Set(ids)].filter((id) => !machines.value[id])
    await Promise.all(
      wanted.map(async (id) => {
        try {
          const { data } = await client.GET('/machines/{id}', { params: { path: { id } } })
          if (data) machines.value = { ...machines.value, [id]: data }
          else if (!missing.value.includes(id)) missing.value = [...missing.value, id]
        } catch {
          // API injoignable : la machine reste affichée par son identifiant court.
          if (!missing.value.includes(id)) missing.value = [...missing.value, id]
        }
      }),
    )
  }

  function remember(list: Machine[]) {
    const next = { ...machines.value }
    for (const m of list) next[m.id] = m
    machines.value = next
  }

  function nameOf(id: string): string {
    return machines.value[id]?.hostname ?? id.slice(0, 8)
  }

  return { machines, missing, resolve, remember, nameOf }
}
