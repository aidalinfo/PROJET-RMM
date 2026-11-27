// Groupes de machines de l'organisation active (`GET /groups`), partagés par la barre latérale, la liste
// des appareils, le détail et l'enrôlement. Rechargés au changement d'organisation et après chaque
// modification (`reload`).
import type { Schemas } from '@rmm/api-client'

export type MachineGroup = Schemas['GroupDto']
export type ConsentMode = Schemas['ConsentModeDto']
export const CONSENT_MODES: ConsentMode[] = ['prompt', 'notify', 'none']

const GROUP_PAGE = 200

let inflight: { org: string; promise: Promise<void> } | null = null

export function useMachineGroups() {
  const { activeOrganizationId } = useConsole()
  const api = useRmmClient()
  const groups = useState<MachineGroup[]>('rmm-groups', () => [])
  const status = useState<'idle' | 'pending' | 'success' | 'error'>('rmm-groups-status', () => 'idle')
  const loadedFor = useState<string | null>('rmm-groups-org', () => null)
  /** Incrémenté après toute modification du parc (groupe créé, machine déplacée…) : compteurs à refaire. */
  const revision = useState<number>('rmm-parc-revision', () => 0)

  async function load(force = false): Promise<void> {
    const org = activeOrganizationId.value
    if (!org) {
      groups.value = []
      status.value = 'idle'
      loadedFor.value = null
      return
    }
    if (!force && loadedFor.value === org && status.value === 'success') return
    if (!force && inflight?.org === org) return inflight.promise
    const promise = (async () => {
      status.value = 'pending'
      try {
        const all: MachineGroup[] = []
        let offset: number | null = 0
        while (offset !== null) {
          const from: number = offset
          const { data, error } = await api.GET('/groups', { params: { query: { limit: GROUP_PAGE, offset: from } } })
          if (error || !data) throw error ?? new Error('groups')
          all.push(...data.items)
          offset = data.next_offset ?? null
        }
        if (activeOrganizationId.value !== org) return
        groups.value = all.sort((a, b) => a.name.localeCompare(b.name))
        status.value = 'success'
      } catch {
        if (activeOrganizationId.value !== org) return
        groups.value = []
        status.value = 'error'
      } finally {
        loadedFor.value = org
        if (inflight?.org === org) inflight = null
      }
    })()
    inflight = { org, promise }
    return promise
  }

  if (loadedFor.value !== activeOrganizationId.value || status.value === 'idle') void load()

  function groupName(id: string | null | undefined): string {
    return groups.value.find((g) => g.id === id)?.name ?? ''
  }

  async function reload(): Promise<void> {
    revision.value++
    await load(true)
  }

  return { groups, status, revision, groupName, reload }
}

/** Boîte « Nouveau groupe » / « Modifier le groupe », ouvrable depuis la barre latérale et la liste. */
export function useGroupEditor() {
  const open = useState<boolean>('rmm-group-editor-open', () => false)
  const editing = useState<MachineGroup | null>('rmm-group-editor-group', () => null)
  return {
    open,
    editing,
    create() {
      editing.value = null
      open.value = true
    },
    edit(group: MachineGroup) {
      editing.value = group
      open.value = true
    },
  }
}
