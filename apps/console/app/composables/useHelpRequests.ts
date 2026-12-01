// Compteur du menu « Appareils » (lot 13) : appareils de l'organisation ACTIVE dont l'utilisateur a une
// demande d'aide ouverte. Rien sans la capacité `view_machines`. Une demande naît côté agent, sans
// événement vers la console : le compteur est relu périodiquement et à chaque changement de page.

/** Relecture périodique du compteur. */
export const HELP_REQUESTS_POLL_MS = 60_000

let latestHelp = 0

export function useHelpRequests() {
  const { activeOrganizationId } = useConsole()
  const { can, status } = useRmmMe()
  const api = useRmmClient()
  const count = useState<number>('rmm-help-requests-open', () => 0)

  async function refresh(): Promise<void> {
    const mine = ++latestHelp
    if (!activeOrganizationId.value || status.value !== 'success' || !can('view_machines')) {
      count.value = 0
      return
    }
    try {
      const { data, error } = await api.GET('/machines', { params: { query: { help_requested: true, limit: 1 } } })
      if (mine !== latestHelp) return
      count.value = error || !data ? 0 : data.total
    } catch {
      if (mine !== latestHelp) return
      // API injoignable : pas de compteur plutôt qu'un compteur faux.
      count.value = 0
    }
  }

  return { count, refresh }
}

/** Tient le compteur à jour (coque `layouts/default.vue`). */
export function watchHelpRequests(): ReturnType<typeof useHelpRequests> {
  const help = useHelpRequests()
  const { activeOrganizationId } = useConsole()
  const { status } = useRmmMe()
  const route = useRoute()
  watch([activeOrganizationId, status], () => void help.refresh(), { immediate: true })
  watch(() => route.fullPath, () => void help.refresh())
  let timer: ReturnType<typeof setInterval> | undefined
  onMounted(() => {
    timer = setInterval(() => void help.refresh(), HELP_REQUESTS_POLL_MS)
  })
  onBeforeUnmount(() => clearInterval(timer))
  return help
}
