// Pages de l'aide (ADR 0016) : fichiers Markdown du paquet @rmm/user-docs, inclus dans la construction
// par Vite (texte brut), lus par le lecteur maison du paquet et rendus par UserDocBlocks.vue, sans
// `v-html`. Aucun appel réseau : l'aide est celle de la version installée.
import { type Block, type Inline, isUserDocSlug, parseUserDoc, plainText, USER_DOC_LOCALES, USER_DOC_META, USER_DOC_PAGES, type UserDoc, type UserDocLocale, type UserDocSlug } from '@rmm/user-docs'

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

/** Texte brut de blocs (recherche, temps de lecture) : prose, listes, code et encadrés. */
export function blocksText(blocks: readonly Block[]): string {
  return blocks
    .map((b) => {
      switch (b.type) {
        case 'heading':
        case 'paragraph':
          return plainText(b.children)
        case 'list':
          return b.items.map(plainText).join(' ')
        case 'code':
          return b.text
        case 'callout':
          return blocksText(b.blocks)
      }
    })
    .join(' ')
}

export interface UserDocSection {
  /** Ancre du titre de niveau 2 (inchangée : les liens `./page.md#ancre` y mènent). */
  id: string
  /** Titre affiché, sans le préfixe « Étape N : » quand la section est une étape. */
  title: Inline[]
  /** Numéro de l'étape (« Étape 2 : … », « Step 2: … »), sinon `null`. */
  step: number | null
  blocks: Block[]
}

const STEP = /^(?:Étape|Etape|Step)\s+(\d+)\s*:\s*/i

function stepTitle(children: readonly Inline[]): { step: number | null; title: Inline[] } {
  const first = children[0]
  const m = first?.type === 'text' ? STEP.exec(first.text) : null
  if (!first || first.type !== 'text' || !m) return { step: null, title: [...children] }
  const rest = first.text.slice(m[0].length)
  const head: Inline[] = rest ? [{ type: 'text', text: rest.charAt(0).toLocaleUpperCase() + rest.slice(1) }] : []
  return { step: Number(m[1]), title: [...head, ...children.slice(1)] }
}

/**
 * Page découpée aux titres de niveau 2 : introduction (blocs avant le premier titre, sans le premier
 * paragraphe, déjà affiché comme sommaire) puis une section par titre. Les titres de niveau 3 restent
 * dans leur section.
 */
export function userDocSections(doc: UserDoc): { intro: Block[]; sections: UserDocSection[] } {
  const intro: Block[] = []
  const sections: UserDocSection[] = []
  let summarySkipped = false
  for (const block of doc.blocks) {
    if (block.type === 'heading' && block.level === 2) {
      sections.push({ id: block.id, ...stepTitle(block.children), blocks: [] })
    } else if (sections.length) {
      sections[sections.length - 1]!.blocks.push(block)
    } else if (block.type === 'paragraph' && !summarySkipped) {
      summarySkipped = true
    } else {
      intro.push(block)
    }
  }
  return { intro, sections }
}

/** Minutes de lecture estimées (200 mots par minute, 1 au moins). */
export function readMinutes(doc: UserDoc): number {
  const words = blocksText(doc.blocks).split(/\s+/).filter(Boolean).length
  return Math.max(1, Math.ceil(words / 200))
}

export interface UserDocHit {
  slug: UserDocSlug
  /** Ancre de la section trouvée ; `null` pour la page elle-même. */
  anchor: string | null
  title: string
  /** Titre de la page qui contient la section (ou de la page elle-même). */
  page: string
  icon: string
}

const fold = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()

/** Recherche dans l'aide de la langue : pages (titre, sommaire) puis sections (titre et contenu). */
export function searchUserDocs(locale: string, query: string): UserDocHit[] {
  const q = fold(query.trim())
  if (!q) return []
  return USER_DOC_PAGES.flatMap((slug) => {
    const doc = userDoc(locale, slug)
    if (!doc) return []
    const hits: UserDocHit[] = []
    if (fold(`${doc.title} ${doc.summary}`).includes(q)) hits.push({ slug, anchor: null, title: doc.title, page: doc.title, icon: USER_DOC_META[slug].icon })
    for (const section of userDocSections(doc).sections) {
      const title = plainText(section.title)
      if (fold(`${title} ${blocksText(section.blocks)}`).includes(q)) hits.push({ slug, anchor: section.id, title, page: doc.title, icon: 'subdirectory-arrow-right' })
    }
    return hits
  })
}
