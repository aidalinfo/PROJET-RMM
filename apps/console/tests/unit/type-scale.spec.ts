// Brandbook, échelle de texte et largeurs de page (#121, #122) : les gabarits ne prennent leurs tailles
// que dans les jetons de app/assets/css/main.css (`text-caption` … `text-section`, `rmm-h1`, `rmm-h2`) et
// leurs largeurs de page dans `max-w-form` / `max-w-read` / `max-w-page`. Une taille écrite à la main
// (`text-[13px]`) ou prise dans l'échelle de Tailwind (`text-xs`) fait échouer le test.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'

import { describe, expect, it } from 'vitest'

const root = new URL('../../', import.meta.url).pathname

function vueFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return vueFiles(p)
    return p.endsWith('.vue') ? [p] : []
  })
}

const HANDWRITTEN_SIZE = /\btext-\[[\d.]+(?:px|rem)\]|\btext-(?:xs|sm|base|lg|xl|\dxl)\b/g
// Largeur de page : 700 px et plus (les colonnes, champs et paragraphes plus étroits gardent la leur).
const PAGE_WIDTH = /\bmax-w-\[(?:[7-9]\d\d|\d{4,})px\]/g

// Planches hors de l'échelle, que le brandbook exempte (affichages, pas du texte de lecture).
const SIZE_EXCEPTIONS: Record<string, string[]> = {
  'app/layouts/auth.vue': ['text-[46px]'], // accroche du panneau de connexion
  'app/pages/login/two-factor.vue': ['text-[28px]'], // saisie du code à six chiffres
  'app/pages/settings/organization.vue': ['text-[26px]'], // initiale du logo de l'organisation
  'app/pages/settings/profile.vue': ['text-[22px]'], // initiales de l'avatar
}

export function findHandwritten(source: string, allowed: string[] = []): string[] {
  return [...source.matchAll(HANDWRITTEN_SIZE)].map((m) => m[0]).filter((c) => !allowed.includes(c))
}

describe('échelle de texte et largeurs du brandbook', () => {
  const files = vueFiles(join(root, 'app'))

  it('le détecteur signale les tailles à la main et celles de Tailwind', () => {
    expect(findHandwritten('<p class="text-[13px] text-xs text-ui text-(--text-2) text-left">')).toEqual(['text-[13px]', 'text-xs'])
  })

  it.each(files.map((f) => [relative(root, f), f]))('%s', (name, file) => {
    const source = readFileSync(file, 'utf8')
    expect(findHandwritten(source, SIZE_EXCEPTIONS[name])).toEqual([])
    // Largeur de page : pages et coque. Modales et panneau de connexion gardent leur largeur propre.
    if (name.startsWith('app/pages/') || name === 'app/layouts/default.vue' || name === 'app/components/SettingsShell.vue') {
      expect(source.match(PAGE_WIDTH) ?? []).toEqual([])
    }
  })
})
