// Lot 1, critère 4 : aucun texte en dur dans les gabarits. Chaque fichier .vue est analysé par le
// compilateur de Vue : un nœud de texte ou un attribut d'interface (placeholder, title, aria-label…)
// qui contient des lettres hors interpolation fait échouer le test.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'

import { parse } from '@vue/compiler-sfc'
import { describe, expect, it } from 'vitest'

const root = new URL('../../', import.meta.url).pathname
const TEXT_ATTRS = new Set(['placeholder', 'title', 'aria-label', 'alt', 'label', 'description', 'primary-label', 'primaryLabel'])
// Nœuds : 1 élément, 2 texte, 3 commentaire, 5 interpolation, 6 attribut.
interface AstNode {
  type: number
  content?: string
  tag?: string
  props?: { type: number; name: string; value?: { content: string } }[]
  children?: AstNode[]
  loc: { start: { line: number } }
}

function vueFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return vueFiles(p)
    return p.endsWith('.vue') ? [p] : []
  })
}

const hasLetters = (s: string) => /\p{L}/u.test(s)

export function findHardcoded(ast: AstNode, file: string, out: string[] = []): string[] {
  if (ast.type === 2 && ast.content && hasLetters(ast.content)) {
    out.push(`${file}:${ast.loc.start.line} texte « ${ast.content.trim()} »`)
  }
  if (ast.type === 1) {
    for (const prop of ast.props ?? []) {
      if (prop.type === 6 && TEXT_ATTRS.has(prop.name) && prop.value && hasLetters(prop.value.content)) {
        out.push(`${file}:${ast.loc.start.line} attribut ${prop.name}="${prop.value.content}"`)
      }
    }
  }
  for (const child of ast.children ?? []) findHardcoded(child, file, out)
  return out
}

describe('gabarits sans texte en dur', () => {
  const files = vueFiles(join(root, 'app'))

  it('trouve les gabarits', () => {
    expect(files.length).toBeGreaterThan(15)
  })

  it('le détecteur signale bien un texte et un attribut en dur', () => {
    const { descriptor } = parse('<template><p title="Bonjour">Salut {{ x }}</p><i>{{ $t("a") }}</i><!-- note --></template>')
    const found = findHardcoded(descriptor.template?.ast as unknown as AstNode, 'exemple.vue')
    expect(found).toHaveLength(2)
  })

  it.each(files.map((f) => [relative(root, f), f]))('%s', (_name, file) => {
    const { descriptor, errors } = parse(readFileSync(file, 'utf8'), { filename: file })
    expect(errors).toEqual([])
    const ast = descriptor.template?.ast as unknown as AstNode | undefined
    expect(ast ? findHardcoded(ast, relative(root, file)) : []).toEqual([])
  })
})
