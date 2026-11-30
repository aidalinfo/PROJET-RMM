import { describe, expect, it } from 'vitest'

import { type Block, headingId, type Inline, parseInline, parseUserDoc } from '../src/markdown'

const inline = (source: string) => {
  const errors: string[] = []
  return { nodes: parseInline(source, 1, errors), errors }
}

describe('parseUserDoc', () => {
  it('titre, sommaire, titres avec ancre, paragraphes joints', () => {
    const { doc, errors } = parseUserDoc('# Installer\n\nPremière ligne\nsuite.\n\n## Avant de commencer\n\n### Étape 1\n')
    expect(errors).toEqual([])
    expect(doc.title).toBe('Installer')
    expect(doc.summary).toBe('Première ligne suite.')
    expect(doc.blocks).toEqual<Block[]>([
      { type: 'paragraph', children: [{ type: 'text', text: 'Première ligne suite.' }] },
      { type: 'heading', level: 2, id: 'avant-de-commencer', children: [{ type: 'text', text: 'Avant de commencer' }] },
      { type: 'heading', level: 3, id: 'etape-1', children: [{ type: 'text', text: 'Étape 1' }] },
    ])
  })

  it('ancres uniques quand deux titres se répètent', () => {
    const { doc } = parseUserDoc('# T\n\n## Vérifier\n\n## Vérifier\n')
    expect(doc.blocks.map((b) => (b.type === 'heading' ? b.id : null))).toEqual(['verifier', 'verifier-2'])
  })

  it('listes à puces et numérotées, ligne de continuation', () => {
    const { doc, errors } = parseUserDoc('# T\n\n- un\n- deux\n  suite\n\n1. a\n2. b\n')
    expect(errors).toEqual([])
    expect(doc.blocks).toEqual<Block[]>([
      { type: 'list', ordered: false, items: [[{ type: 'text', text: 'un' }], [{ type: 'text', text: 'deux suite' }]] },
      { type: 'list', ordered: true, items: [[{ type: 'text', text: 'a' }], [{ type: 'text', text: 'b' }]] },
    ])
  })

  it('bloc de code : texte brut, langage et attributs', () => {
    const { doc, errors } = parseUserDoc('# T\n\n```powershell rmm-install=windows-x64 file=rmm-agent.exe\n$a = **pas du gras** <b>\n\n  indenté\n```\n')
    expect(errors).toEqual([])
    expect(doc.blocks).toEqual<Block[]>([
      { type: 'code', lang: 'powershell', meta: { 'rmm-install': 'windows-x64', file: 'rmm-agent.exe' }, text: '$a = **pas du gras** <b>\n\n  indenté' },
    ])
  })

  it('encadrés : type annoncé, note par défaut, contenu lu comme des blocs', () => {
    const { doc, errors } = parseUserDoc('# T\n\n> [!WARNING]\n> Attention **ici**.\n>\n> - point\n\n> simple\n')
    expect(errors).toEqual([])
    expect(doc.blocks).toEqual<Block[]>([
      {
        type: 'callout',
        kind: 'warning',
        blocks: [
          { type: 'paragraph', children: [{ type: 'text', text: 'Attention ' }, { type: 'strong', children: [{ type: 'text', text: 'ici' }] }, { type: 'text', text: '.' }] },
          { type: 'list', ordered: false, items: [[{ type: 'text', text: 'point' }]] },
        ],
      },
      { type: 'callout', kind: 'note', blocks: [{ type: 'paragraph', children: [{ type: 'text', text: 'simple' }] }] },
    ])
  })

  it('erreurs : titre manquant, second titre de niveau 1, niveau 4, bloc non fermé, liste imbriquée', () => {
    expect(parseUserDoc('Texte').errors).toEqual(['ligne 1 : titre de niveau 1 manquant'])
    expect(parseUserDoc('# A\n\n# B').errors).toEqual(['ligne 3 : un seul titre de niveau 1, en tête de page'])
    expect(parseUserDoc('# A\n\nTexte\n\n# B').errors).toHaveLength(1)
    expect(parseUserDoc('# A\n\n#### D').errors).toEqual(['ligne 3 : titre de niveau 4 non pris en charge (2 ou 3)'])
    expect(parseUserDoc('# A\n\n```sh\necho').errors).toEqual(['ligne 3 : bloc de code non fermé'])
    expect(parseUserDoc('# A\n\n- a\n  - b').errors).toEqual(['ligne 4 : liste imbriquée non prise en charge'])
    expect(parseUserDoc('# A\n\n```sh nimporte\n```').errors).toEqual(['ligne 3 : attribut de bloc de code illisible « nimporte »'])
  })

  it('fins de ligne Windows', () => {
    const { doc, errors } = parseUserDoc('# T\r\n\r\nA\r\nB\r\n')
    expect(errors).toEqual([])
    expect(doc.summary).toBe('A B')
  })
})

describe('parseInline', () => {
  it('code, gras, échappement', () => {
    expect(inline('a `b *c*` **d `e`** \\*f\\*').nodes).toEqual<Inline[]>([
      { type: 'text', text: 'a ' },
      { type: 'code', text: 'b *c*' },
      { type: 'text', text: ' ' },
      { type: 'strong', children: [{ type: 'text', text: 'd ' }, { type: 'code', text: 'e' }] },
      { type: 'text', text: ' *f*' },
    ])
  })

  it('délimiteurs non fermés : texte', () => {
    expect(inline('a ` b ** c [d]').nodes).toEqual<Inline[]>([{ type: 'text', text: 'a ` b ** c [d]' }])
  })

  it('liens autorisés : autre page, ancre, https', () => {
    const { nodes, errors } = inline('[L](./linux.md) [M](./macos.md#tcc) [A](#etape-2) [S](https://example.com/x)')
    expect(errors).toEqual([])
    expect(nodes.filter((n) => n.type === 'link').map((n) => (n.type === 'link' ? n.target : null))).toEqual([
      { kind: 'page', slug: 'linux', anchor: null },
      { kind: 'page', slug: 'macos', anchor: 'tcc' },
      { kind: 'anchor', anchor: 'etape-2' },
      { kind: 'external', url: 'https://example.com/x' },
    ])
  })

  it.each([
    'javascript:alert',
    'JavaScript:alert',
    'data:text/html;base64,PHNjcmlwdD4=',
    'http://example.com',
    '//example.com',
    '/help/linux',
    '../secret.md',
    './Linux.md',
    'linux.md',
    'https://user:pass@example.com',
    'vbscript:x',
  ])('lien refusé et rendu en texte : %s', (href) => {
    const { nodes, errors } = inline(`voir [ici](${href})`)
    expect(errors).toHaveLength(1)
    expect(nodes).toEqual<Inline[]>([{ type: 'text', text: 'voir ici' }])
  })

  it('HTML : du texte, jamais une balise', () => {
    const { doc, errors } = parseUserDoc('# T\n\n<script>alert(1)</script> <img src=x onerror=alert(1)>\n')
    expect(errors).toEqual([])
    expect(doc.blocks).toEqual<Block[]>([{ type: 'paragraph', children: [{ type: 'text', text: '<script>alert(1)</script> <img src=x onerror=alert(1)>' }] }])
  })
})

describe('headingId', () => {
  it('sans accents, sans ponctuation', () => {
    expect(headingId('Mettre à jour, désinstaller')).toBe('mettre-a-jour-desinstaller')
    expect(headingId('  Étape 2 : TCC ')).toBe('etape-2-tcc')
  })
})
