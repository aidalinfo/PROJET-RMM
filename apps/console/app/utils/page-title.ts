// Titre d'onglet de la console (spec #166, § 3) : « {titre} · PALMI », ou le nom seul si la page n'a pas de
// titre. Posé une fois, à la racine (`app.vue`), donc aussi pour la connexion et la page publique `/d/…` ;
// la page d'erreur, que Nuxt rend À LA PLACE de `app.vue`, le reprend par le même composable.

/** Titre complet de l'onglet à partir du titre de la page et du nom du produit (`app.name`). */
export function pageTitle(title: string | undefined, name: string): string {
  return title ? `${title} · ${name}` : name
}

/** `titleTemplate` de la tête de page, dans la langue courante. */
export function useTitleTemplate(): void {
  const { t } = useI18n()
  useHead({ titleTemplate: (title?: string) => pageTitle(title, t('app.name')) })
}
