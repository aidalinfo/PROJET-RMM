// Lecteur du Markdown restreint de l'aide (ADR 0016) : titres, paragraphes, listes à un niveau, blocs
// de code, encadrés (`> [!NOTE]`, `> [!WARNING]`), et dans le texte `code`, **gras** et liens. Rien
// d'autre : pas de HTML (un `<script>` reste du texte), pas d'image, pas de tableau.
//
// Le résultat est un arbre typé que la console rend par ses composants, jamais par `v-html`. Les liens
// sont filtrés ICI : seuls passent une autre page de l'aide (`./linux.md`, `./linux.md#ancre`), une ancre
// de la page (`#ancre`) et une adresse `https:`. Tout autre lien (`javascript:`, `data:`, `http:`,
// chemin relatif…) est une erreur et reste du texte.

export type LinkTarget =
  | { kind: 'page'; slug: string; anchor: string | null }
  | { kind: 'anchor'; anchor: string }
  | { kind: 'external'; url: string }

export type Inline =
  | { type: 'text'; text: string }
  | { type: 'code'; text: string }
  | { type: 'strong'; children: Inline[] }
  | { type: 'link'; target: LinkTarget; children: Inline[] }

export type CalloutKind = 'note' | 'tip' | 'warning'

export type Block =
  | { type: 'heading'; level: 2 | 3; id: string; children: Inline[] }
  | { type: 'paragraph'; children: Inline[] }
  | { type: 'list'; ordered: boolean; items: Inline[][] }
  | { type: 'code'; lang: string; meta: Record<string, string>; text: string }
  | { type: 'callout'; kind: CalloutKind; blocks: Block[] }

export interface UserDoc {
  /** Titre de niveau 1, obligatoire et unique, en première ligne. */
  title: string
  /** Texte du premier paragraphe (sommaire de l'index de l'aide). */
  summary: string
  blocks: Block[]
}

export interface ParseResult {
  doc: UserDoc
  /** Constructions refusées (`ligne N : …`) ; vide pour une page publiable. */
  errors: string[]
}

const FENCE = /^```([A-Za-z0-9_-]*)[ \t]*(.*)$/
const HEADING = /^(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$/
const LIST_ITEM = /^([-*]|\d+\.)[ \t]+(.*)$/
const CALLOUT = /^\[!(NOTE|TIP|WARNING)\][ \t]*$/
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/
const CALLOUT_KINDS: Record<string, CalloutKind> = { NOTE: 'note', TIP: 'tip', WARNING: 'warning' }

/** Ancre d'un titre : minuscules sans accents, mots reliés par `-` (`Avant de commencer` → `avant-de-commencer`). */
export function headingId(text: string): string {
  return text
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
}

/** Texte brut d'une suite d'éléments (sommaire, ancres). */
export function plainText(nodes: readonly Inline[]): string {
  return nodes.map((n) => (n.type === 'text' || n.type === 'code' ? n.text : plainText(n.children))).join('')
}

/** `key=valeur` séparés par des espaces, après le langage d'un bloc de code (` ```sh rmm-install=debian-amd64 `). */
function parseMeta(text: string, line: number, errors: string[]): Record<string, string> {
  const meta: Record<string, string> = {}
  for (const part of text.split(/\s+/).filter(Boolean)) {
    const m = /^([a-z][a-z0-9-]*)=(\S+)$/.exec(part)
    if (m) meta[m[1]!] = m[2]!
    else errors.push(`ligne ${line} : attribut de bloc de code illisible « ${part} »`)
  }
  return meta
}

function parseLink(href: string): LinkTarget | null {
  if (href.startsWith('#')) {
    const anchor = href.slice(1)
    return SLUG.test(anchor) ? { kind: 'anchor', anchor } : null
  }
  const page = /^\.\/([a-z0-9-]+)\.md(?:#([a-z0-9-]+))?$/.exec(href)
  if (page) return SLUG.test(page[1]!) && (!page[2] || SLUG.test(page[2])) ? { kind: 'page', slug: page[1]!, anchor: page[2] ?? null } : null
  let url: URL
  try {
    url = new URL(href)
  } catch {
    return null
  }
  return url.protocol === 'https:' && !url.username && !url.password ? { kind: 'external', url: url.toString() } : null
}

/** Texte d'une ligne : `code`, **gras**, [lien](cible) et `\` qui protège le caractère suivant. */
export function parseInline(source: string, line: number, errors: string[]): Inline[] {
  const out: Inline[] = []
  let text = ''
  const flush = () => {
    if (text) out.push({ type: 'text', text })
    text = ''
  }
  let i = 0
  while (i < source.length) {
    const c = source[i]!
    if (c === '\\' && i + 1 < source.length && /[\\`*[\]()#>_-]/.test(source[i + 1]!)) {
      text += source[i + 1]
      i += 2
      continue
    }
    if (c === '`') {
      const end = source.indexOf('`', i + 1)
      if (end > i + 1) {
        flush()
        out.push({ type: 'code', text: source.slice(i + 1, end) })
        i = end + 1
        continue
      }
    }
    if (c === '*' && source[i + 1] === '*') {
      const end = source.indexOf('**', i + 2)
      if (end > i + 2) {
        flush()
        out.push({ type: 'strong', children: parseInline(source.slice(i + 2, end), line, errors) })
        i = end + 2
        continue
      }
    }
    if (c === '[') {
      const m = /^\[([^\]]+)\]\(([^)\s]+)\)/.exec(source.slice(i))
      if (m) {
        const target = parseLink(m[2]!)
        if (target) {
          flush()
          out.push({ type: 'link', target, children: parseInline(m[1]!, line, errors) })
        } else {
          errors.push(`ligne ${line} : lien refusé « ${m[2]} » (autorisés : ./page.md, #ancre, https:)`)
          text += m[1]
        }
        i += m[0].length
        continue
      }
    }
    text += c
    i += 1
  }
  flush()
  return out
}

interface Line {
  text: string
  /** Numéro dans le fichier, pour les messages d'erreur. */
  n: number
}

function parseBlocks(lines: readonly Line[], errors: string[], ids: Map<string, number>, allowTitle: { title: string | null }): Block[] {
  const blocks: Block[] = []
  let paragraph: Line[] = []
  const flushParagraph = () => {
    if (paragraph.length) {
      blocks.push({ type: 'paragraph', children: parseInline(paragraph.map((l) => l.text.trim()).join(' '), paragraph[0]!.n, errors) })
    }
    paragraph = []
  }

  let i = 0
  while (i < lines.length) {
    const { text, n } = lines[i]!

    if (text.trim() === '') {
      flushParagraph()
      i += 1
      continue
    }

    const fence = FENCE.exec(text)
    if (fence) {
      flushParagraph()
      const end = lines.findIndex((l, j) => j > i && l.text.trimEnd() === '```')
      if (end < 0) {
        errors.push(`ligne ${n} : bloc de code non fermé`)
        return blocks
      }
      blocks.push({ type: 'code', lang: fence[1] ?? '', meta: parseMeta(fence[2] ?? '', n, errors), text: lines.slice(i + 1, end).map((l) => l.text).join('\n') })
      i = end + 1
      continue
    }

    const heading = HEADING.exec(text)
    if (heading) {
      flushParagraph()
      const level = heading[1]!.length
      const children = parseInline(heading[2]!, n, errors)
      if (level === 1) {
        if (allowTitle.title === null && blocks.length === 0) allowTitle.title = plainText(children)
        else errors.push(`ligne ${n} : un seul titre de niveau 1, en tête de page`)
      } else if (level === 2 || level === 3) {
        const base = headingId(plainText(children)) || 'section'
        const seen = ids.get(base) ?? 0
        ids.set(base, seen + 1)
        blocks.push({ type: 'heading', level, id: seen ? `${base}-${seen + 1}` : base, children })
      } else {
        errors.push(`ligne ${n} : titre de niveau ${level} non pris en charge (2 ou 3)`)
      }
      i += 1
      continue
    }

    if (text.startsWith('>')) {
      flushParagraph()
      const inner: Line[] = []
      while (i < lines.length && lines[i]!.text.startsWith('>')) {
        inner.push({ text: lines[i]!.text.replace(/^> ?/, ''), n: lines[i]!.n })
        i += 1
      }
      const marker = CALLOUT.exec(inner[0]?.text ?? '')
      const kind = marker ? CALLOUT_KINDS[marker[1]!]! : 'note'
      blocks.push({ type: 'callout', kind, blocks: parseBlocks(marker ? inner.slice(1) : inner, errors, ids, { title: '' }) })
      continue
    }

    const item = LIST_ITEM.exec(text)
    if (item) {
      flushParagraph()
      const ordered = item[1] !== '-' && item[1] !== '*'
      const items: Line[][] = []
      while (i < lines.length) {
        const current = lines[i]!
        const m = LIST_ITEM.exec(current.text)
        if (m && (m[1] !== '-' && m[1] !== '*') === ordered) {
          items.push([{ text: m[2]!, n: current.n }])
        } else if (/^[ \t]+\S/.test(current.text) && items.length) {
          if (LIST_ITEM.test(current.text.trim())) errors.push(`ligne ${current.n} : liste imbriquée non prise en charge`)
          items[items.length - 1]!.push({ text: current.text.trim(), n: current.n })
        } else {
          break
        }
        i += 1
      }
      blocks.push({ type: 'list', ordered, items: items.map((parts) => parseInline(parts.map((p) => p.text).join(' '), parts[0]!.n, errors)) })
      continue
    }

    paragraph.push(lines[i]!)
    i += 1
  }
  flushParagraph()
  return blocks
}

/** Lit une page de l'aide. Une page publiable a un titre de niveau 1 et aucune erreur. */
export function parseUserDoc(source: string): ParseResult {
  const errors: string[] = []
  const lines = source.replace(/\r\n?/g, '\n').split('\n').map((text, k) => ({ text, n: k + 1 }))
  const title = { title: null as string | null }
  const blocks = parseBlocks(lines, errors, new Map(), title)
  if (title.title === null) errors.push('ligne 1 : titre de niveau 1 manquant')
  const first = blocks.find((b) => b.type === 'paragraph')
  return {
    doc: { title: title.title ?? '', summary: first?.type === 'paragraph' ? plainText(first.children) : '', blocks },
    errors,
  }
}
