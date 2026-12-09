// Entrée du menu « ⋯ » (`RmmMoreMenu.vue`, #125 arbitrage 5).
export interface MoreMenuItem {
  label: string
  /** Icône au format de Nuxt UI (`i-material-symbols-…`). */
  icon?: string
  to?: string
  disabled?: boolean
  /** Action destructive (rouge) ; sa confirmation reste à l'écran qui la porte. */
  danger?: boolean
  onSelect?: () => void
  /** Repère de test de l'entrée. */
  test?: string
}
