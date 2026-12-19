// Code source correspondant (AGPL-3.0 § 6(d) et § 13, issue #257) : lien gratuit vers le source EXACT de ce qui
// tourne, et instructions de construction.
//
// AUCUN dépôt par défaut : ce module ne connaît aucune adresse. Tout vient de la configuration publique, posée
// à la construction de l'image console (Dockerfile, workflow) :
//   - `runtimeConfig.public.source.repository` (NUXT_PUBLIC_SOURCE_REPOSITORY) : dépôt, https seulement ;
//   - `runtimeConfig.public.source.commit`     (NUXT_PUBLIC_SOURCE_COMMIT)     : SHA Git, 40 hexadécimaux ;
//   - `runtimeConfig.public.source.ref`        (NUXT_PUBLIC_SOURCE_REF)        : ref complète du workflow,
//     `refs/tags/vX.Y.Z` en release. Le tag n'existe que si la ref vaut EXACTEMENT cette forme ; toute autre
//     ref (branche, PR, fork modifié) est « hors release » et le source est désigné par le commit.
// Jamais de repli vers le dépôt amont, jamais de tag déduit de la version affichée : si la configuration est
// invalide, on affiche le commit exact ou un message clair, sans lien inventé (tests/unit/source-code.spec.ts).

/** `runtimeConfig.public.source`. */
export interface SourcePublicConfig {
  repository?: string
  commit?: string
  ref?: string
}

export type SourceTarget = 'windows' | 'linux' | 'macos' | 'android' | 'server'

/**
 * - `tag` : dépôt valide et tag de release ;
 * - `commit` : dépôt valide, pas de tag, commit exact ;
 * - `unidentified` : dépôt valide, ni tag ni commit (aucun lien) ;
 * - `commit-only` : dépôt absent ou invalide, mais commit exact connu (affiché, aucun lien) ;
 * - `unconfigured` : ni dépôt valide ni commit (message seulement).
 */
export type SourceState = 'tag' | 'commit' | 'unidentified' | 'commit-only' | 'unconfigured'

/** Document de construction de chaque cible, dans le dépôt à la version (le Dockerfile est dans `build/<dossier>`). */
const BUILD_DOCS: Record<SourceTarget, { doc: string; dir: string }> = {
  windows: { doc: 'docs/exploitation/binaires-agent.md', dir: 'build/agent-windows' },
  linux: { doc: 'docs/exploitation/agent-linux.md', dir: 'build/agent-linux' },
  macos: { doc: 'docs/exploitation/agent-macos.md', dir: 'build/agent-macos' },
  android: { doc: 'docs/exploitation/agent-android.md', dir: 'build/agent-android' },
  server: { doc: 'docs/exploitation/installation.md', dir: 'build/server' },
}

export interface SourceLinks {
  state: SourceState
  /** Dépôt normalisé, ou `null` s'il est absent ou invalide. */
  repository: string | null
  /** Tag de release, seulement si la ref vaut `refs/tags/vX.Y.Z`. */
  tag: string | null
  /** Commit exact (minuscules), ou `null`. */
  commit: string | null
  /** Source exact : page du dépôt au tag ou au commit ; `null` sans dépôt ou sans version identifiée. */
  tree: string | null
  /** Archive du source au tag ou au commit. */
  archive: string | null
  /** Instructions de construction de la cible, à la version. */
  build: string | null
  /** Dossier des Dockerfile de la cible, à la version. */
  buildDir: string | null
}

/** Dépôt de la configuration s'il est valide (`https://`, sans identifiants, requête ni fragment), sinon `null`. */
export function sourceRepository(config: SourcePublicConfig | undefined): string | null {
  const raw = config?.repository?.trim()
  if (!raw) return null
  try {
    const url = new URL(raw)
    if (url.protocol === 'https:' && url.hostname && !url.username && !url.password && !url.search && !url.hash) {
      return `${url.origin}${url.pathname.replace(/\/+$/, '').replace(/\.git$/, '')}`
    }
  } catch {
    // adresse invalide : aucun dépôt, jamais de valeur de remplacement
  }
  return null
}

/** Commit exact : SHA Git de 40 hexadécimaux, sinon `null`. */
export function sourceCommit(config: SourcePublicConfig | undefined): string | null {
  const raw = config?.commit?.trim()
  return raw && /^[0-9a-fA-F]{40}$/.test(raw) ? raw.toLowerCase() : null
}

/** Tag de release : seulement si la ref vaut exactement `refs/tags/vX.Y.Z`. */
export function sourceTag(config: SourcePublicConfig | undefined): string | null {
  const m = /^refs\/tags\/(v\d+\.\d+\.\d+)$/.exec(config?.ref?.trim() ?? '')
  return m ? m[1]! : null
}

/** Liens du source de ce qui tourne, selon la configuration seule (voir l'en-tête pour les cinq états). */
export function buildSourceLinks(config: SourcePublicConfig | undefined, target: SourceTarget = 'windows'): SourceLinks {
  const repository = sourceRepository(config)
  const commit = sourceCommit(config)
  const tag = repository ? sourceTag(config) : null
  const none = { tree: null, archive: null, build: null, buildDir: null }
  if (!repository) {
    return { state: commit ? 'commit-only' : 'unconfigured', repository: null, tag: null, commit, ...none }
  }
  const ref = tag ?? commit
  if (!ref) return { state: 'unidentified', repository, tag: null, commit: null, ...none }
  const build = BUILD_DOCS[target]
  return {
    state: tag ? 'tag' : 'commit',
    repository,
    tag,
    commit,
    tree: `${repository}/tree/${ref}`,
    archive: tag ? `${repository}/archive/refs/tags/${tag}.tar.gz` : `${repository}/archive/${ref}.tar.gz`,
    build: `${repository}/blob/${ref}/${build.doc}`,
    buildDir: `${repository}/tree/${ref}/${build.dir}`,
  }
}
