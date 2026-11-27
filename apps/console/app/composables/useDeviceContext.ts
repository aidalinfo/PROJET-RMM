// Machine affichée par le détail d'un appareil (`pages/devices/[id].vue`), transmise aux onglets
// (pages enfants `pages/devices/[id]/*.vue`). Un onglet ajouté par un autre écran peut aussi se
// contenter du paramètre de route `id`.
import type { Schemas } from '@rmm/api-client'
import type { InjectionKey, Ref } from 'vue'

export type DeviceMachine = Schemas['MachineDto']

export interface DeviceContext {
  machine: Ref<DeviceMachine | null>
  reload: () => Promise<void>
}

export const DEVICE_CONTEXT: InjectionKey<DeviceContext> = Symbol('rmm-device')

export function useDeviceContext(): DeviceContext {
  const ctx = inject(DEVICE_CONTEXT, null)
  if (!ctx) throw new Error('useDeviceContext : hors du détail d’un appareil')
  return ctx
}
