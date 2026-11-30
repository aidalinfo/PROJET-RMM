// Pages de l'aide (ADR 0016) : fichiers Markdown du paquet @rmm/user-docs, inclus dans la construction
// par Vite (texte brut), lus par le lecteur maison du paquet et rendus par UserDocBlocks.vue, sans
// `v-html`. Aucun appel réseau : l'aide est celle de la version installée.
import { isUserDocSlug, parseUserDoc, USER_DOC_LOCALES, USER_DOC_PAGES, type UserDoc, type UserDocLocale, type UserDocSlug } from '@rmm/user-docs'

const sources = import.meta.glob<string>('../../../../packages/user-docs/content/*/*.md', { query: '?raw', import: 'default', eager: true })

const byKey = new Map<string, string>()
for (const [path, source] of Object.entries(sources)) {
  const m = /\/content\/([a-z]+)\/([a-z0-9-]+)\.md$/.exec(path)
  if (m) byKey.set(`${m[1]}/${m[2]}`, source)
}

const parsed = new Map<string, UserDoc>()

/** Langue de l'aide pour une langue de la console (français à défaut). */
export function userDocLocale(locale: string): UserDocLocale {
  return (USER_DOC_LOCALES as readonly string[]).includes(locale) ? (locale as UserDocLocale) : 'fr'
}

/** Page lue dans la langue demandée, ou `null` si elle n'existe pas. */
export function userDoc(locale: string, slug: string): UserDoc | null {
  if (!isUserDocSlug(slug)) return null
  const key = `${userDocLocale(locale)}/${slug}`
  const cached = parsed.get(key)
  if (cached) return cached
  const source = byKey.get(key)
  if (source === undefined) return null
  const { doc } = parseUserDoc(source)
  parsed.set(key, doc)
  return doc
}

export interface UserDocEntry {
  slug: UserDocSlug
  title: string
  summary: string
}

/** Index de l'aide : pages du catalogue, dans son ordre. */
export function userDocIndex(locale: string): UserDocEntry[] {
  return USER_DOC_PAGES.flatMap((slug) => {
    const doc = userDoc(locale, slug)
    return doc ? [{ slug, title: doc.title, summary: doc.summary }] : []
  })
}

/** Route d'une page de l'aide. */
export const userDocPath = (slug: string, anchor?: string | null): string => `/help/${slug}${anchor ? `#${anchor}` : ''}`
