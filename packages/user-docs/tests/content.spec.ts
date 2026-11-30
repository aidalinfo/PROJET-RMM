// Pages publiées : chacune dans chaque langue, sans construction refusée, liens vers des pages et des
// ancres qui existent, et même structure d'une langue à l'autre (titres, blocs de code et leurs
// attributs), pour qu'une traduction ne perde ni une étape ni une commande.
import { readdirSync, readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { USER_DOC_LOCALES, USER_DOC_PAGES } from '../src/catalog'
import { type Block, type Inline, type LinkTarget, parseUserDoc, type UserDoc } from '../src/markdown'

const contentDir = new URL('../content/', import.meta.url)
const read = (locale: string, slug: string) => readFileSync(new URL(`${locale}/${slug}.md`, contentDir), 'utf8')

function links(blocks: readonly Block[]): LinkTarget[] {
  const fromInline = (nodes: readonly Inline[]): LinkTarget[] =>
    nodes.flatMap((n) => (n.type === 'link' ? [n.target, ...fromInline(n.children)] : n.type === 'strong' ? fromInline(n.children) : []))
  return blocks.flatMap((b) => {
    switch (b.type) {
      case 'heading':
      case 'paragraph':
        return fromInline(b.children)
      case 'list':
        return b.items.flatMap(fromInline)
      case 'callout':
        return links(b.blocks)
      case 'code':
        return []
    }
  })
}

function anchors(blocks: readonly Block[]): string[] {
  return blocks.flatMap((b) => (b.type === 'heading' ? [b.id] : b.type === 'callout' ? anchors(b.blocks) : []))
}

/** Squelette comparé d'une langue à l'autre : niveaux de titres, encadrés, blocs de code et leurs attributs. */
function shape(blocks: readonly Block[]): string[] {
  return blocks.flatMap((b) => {
    switch (b.type) {
      case 'heading':
        return [`h${b.level}`]
      case 'code':
        return [`code ${b.lang} ${JSON.stringify(b.meta)}`]
      case 'callout':
        return [`callout ${b.kind}`, ...shape(b.blocks)]
      default:
        return []
    }
  })
}

const docs = new Map<string, UserDoc>()
for (const locale of USER_DOC_LOCALES) {
  for (const slug of USER_DOC_PAGES) {
    const { doc } = parseUserDoc(read(locale, slug))
    docs.set(`${locale}/${slug}`, doc)
  }
}

describe('pages de l’aide', () => {
  it.each(USER_DOC_LOCALES)('%s : exactement les pages du catalogue', (locale) => {
    const files = readdirSync(new URL(`${locale}/`, contentDir)).sort()
    expect(files).toEqual(USER_DOC_PAGES.map((slug) => `${slug}.md`).sort())
  })

  const cases = USER_DOC_LOCALES.flatMap((locale) => USER_DOC_PAGES.map((slug) => [locale, slug] as const))

  it.each(cases)('%s/%s : lisible sans erreur, titre et sommaire', (locale, slug) => {
    const { doc, errors } = parseUserDoc(read(locale, slug))
    expect(errors).toEqual([])
    expect(doc.title).not.toBe('')
    expect(doc.summary).not.toBe('')
  })

  it.each(cases)('%s/%s : liens vers des pages et des ancres existantes', (locale, slug) => {
    const doc = docs.get(`${locale}/${slug}`)!
    for (const target of links(doc.blocks)) {
      if (target.kind === 'external') continue
      const page = target.kind === 'page' ? target.slug : slug
      const other = docs.get(`${locale}/${page}`)
      expect(other, `${locale}/${slug} → ${page}`).toBeDefined()
      if (target.anchor) expect(anchors(other!.blocks), `${locale}/${slug} → ${page}#${target.anchor}`).toContain(target.anchor)
    }
  })

  it.each(USER_DOC_PAGES)('%s : même structure en français et en anglais', (slug) => {
    const [first, ...others] = USER_DOC_LOCALES.map((locale) => shape(docs.get(`${locale}/${slug}`)!.blocks))
    for (const other of others) expect(other).toEqual(first)
  })
})
