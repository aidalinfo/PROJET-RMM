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

// Plus aucune exception (arbitrage du 8 décembre 2026, #121) : code 2FA au jeton `--h1`, initiales dans
// le composant RmmAvatar (taille dérivée du diamètre), accroche de connexion au jeton `text-display`.
const SIZE_EXCEPTIONS: Record<string, string[]> = {}

// Jeton d'affichage réservé à l'accroche du panneau de connexion (bureau seulement).
const DISPLAY = /\btext-display\b/g
const DISPLAY_ALLOWED = 'app/layouts/auth.vue'

export function findHandwritten(source: string, allowed: string[] = []): string[] {
  return [...source.matchAll(HANDWRITTEN_SIZE)].map((m) => m[0]).filter((c) => !allowed.includes(c))
}

describe('échelle de texte et largeurs du brandbook', () => {
  const files = vueFiles(join(root, 'app'))

  it('le détecteur signale les tailles à la main et celles de Tailwind', () => {
    expect(findHandwritten('<p class="text-[13px] text-xs text-ui text-(--text-2) text-left">')).toEqual(['text-[13px]', 'text-xs'])
  })

  it('le jeton `display` ne sert qu’à l’accroche de connexion', () => {
    expect(readFileSync(join(root, DISPLAY_ALLOWED), 'utf8').match(DISPLAY)).toHaveLength(1)
  })

  it.each(files.map((f) => [relative(root, f), f]))('%s', (name, file) => {
    const source = readFileSync(file, 'utf8')
    expect(findHandwritten(source, SIZE_EXCEPTIONS[name])).toEqual([])
    if (name !== DISPLAY_ALLOWED) expect(source.match(DISPLAY) ?? []).toEqual([])
    // Largeur de page : pages et coque. Modales et panneau de connexion gardent leur largeur propre.
    if (name.startsWith('app/pages/') || name === 'app/layouts/default.vue' || name === 'app/components/SettingsShell.vue') {
      expect(source.match(PAGE_WIDTH) ?? []).toEqual([])
    }
  })
})
