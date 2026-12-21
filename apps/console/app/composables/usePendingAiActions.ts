// Compteur du menu « Actions des agents IA » (MCP v2, spec 2026-11-30-mcp-v2-actions §4.6) : demandes
// `pending` de la PERSONNE connectée (celles qu'elle seule peut trancher) dans l'organisation ACTIVE.
// Rien sans la capacité `run_commands`. L'API ne rend pas de total : une page de 50 suffit (rmm-server
// borne à 10 les demandes en attente par personne et par organisation).

/** Taille de la page lue pour compter (au-dessus de la borne serveur de 10 demandes en attente). */
export const PENDING_AI_ACTIONS_PAGE = 50
/** Relecture périodique du compteur : une demande naît côté agent, sans événement vers la console. */
export const PENDING_AI_ACTIONS_POLL_MS = 60_000

let latest = 0

export function usePendingAiActions() {
  const { activeOrganizationId } = useConsole()
  const { canStop, status } = useRmmMe()
  const api = useRmmClient()
  const count = useState<number>('rmm-ai-actions-pending', () => 0)

  async function refresh(): Promise<void> {
    const mine = ++latest
    if (!activeOrganizationId.value || status.value !== 'success' || !canStop('run_commands')) {
      count.value = 0
      return
    }
    try {
      const { data, error } = await api.GET('/ai-actions', { params: { query: { mine: true, status: 'pending', limit: PENDING_AI_ACTIONS_PAGE } } })
      if (mine !== latest) return
      count.value = error || !data ? 0 : data.items.length
    } catch {
      if (mine !== latest) return
      // API injoignable : pas de compteur plutôt qu'un compteur faux.
      count.value = 0
    }
  }

  return { count, refresh }
}

/**
 * Tient le compteur à jour (coque `layouts/default.vue`) : organisation active ou droits connus ou
 * changés, changement de page, et relecture périodique.
 */
export function watchPendingAiActions(): ReturnType<typeof usePendingAiActions> {
  const pending = usePendingAiActions()
  const { activeOrganizationId } = useConsole()
  const { status } = useRmmMe()
  const route = useRoute()
  watch([activeOrganizationId, status], () => void pending.refresh(), { immediate: true })
  watch(() => route.path, () => void pending.refresh())
  let timer: ReturnType<typeof setInterval> | undefined
  onMounted(() => {
    timer = setInterval(() => void pending.refresh(), PENDING_AI_ACTIONS_POLL_MS)
  })
  onBeforeUnmount(() => clearInterval(timer))
  return pending
}
