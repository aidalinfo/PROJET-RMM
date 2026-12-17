// Fil d'Ariane de l'en-tête, posé par chaque page. Un maillon est une clé de traduction, ou un objet : clé
// ou texte déjà lisible (nom d'un appareil), avec un lien facultatif. La coque y ajoute en tête le nom de
// l'organisation active sur les rubriques d'une organisation (#202).
export type Crumb = string | { key?: string; text?: string; to?: string }

export function useBreadcrumbs(keys?: Crumb[]) {
  const crumbs = useState<Crumb[]>('rmm-breadcrumbs', () => [])
  if (keys) crumbs.value = keys
  return crumbs
}
