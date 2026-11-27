// Fil d'Ariane de l'en-tête : liste de clés de traduction posée par chaque page.
export function useBreadcrumbs(keys?: string[]) {
  const crumbs = useState<string[]>('rmm-breadcrumbs', () => [])
  if (keys) crumbs.value = keys
  return crumbs
}
