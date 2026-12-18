// Liens de la mention « logiciel libre » de l'aide (issue #254) : licence (LICENSE, garanties comprises) et
// politique de sécurité (SECURITY.md, versions prises en charge). Ils sont dérivés de l'adresse du dépôt
// configurée (`runtimeConfig.public.repositoryUrl`, tirée du package.json), jamais écrits en dur. Adresse
// vide ou douteuse (pas en https, identifiants, requête, fragment) : aucun lien.

export interface AboutLinks {
  license: string
  security: string
}

export function aboutLinks(repositoryUrl: string | undefined): AboutLinks | null {
  const raw = repositoryUrl?.trim()
  if (!raw) return null
  let base: URL
  try {
    base = new URL(raw)
  } catch {
    return null
  }
  if (base.protocol !== 'https:' || base.username || base.password || base.search || base.hash) return null
  const root = `${base.origin}${base.pathname.replace(/\/+$/, '')}`
  return { license: `${root}/blob/main/LICENSE`, security: `${root}/blob/main/SECURITY.md` }
}
