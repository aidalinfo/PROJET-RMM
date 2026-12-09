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

  // #117, recette du 9/12 (écart F) : une règle `html, body { font-size: … }` plus bas dans la feuille
  // annulait la racine à 16 px. Toute règle dont un sélecteur vise `html` ou `:root` ne fixe la taille qu'à 16 px.
  it('la racine reste à 16 px : aucune autre règle ne réécrit la taille de `html` ou `:root`', () => {
    const css = ['main.css', 'list.css'].map((f) => readFileSync(join(root, 'app/assets/css', f), 'utf8')).join('\n').replace(/\/\*[\s\S]*?\*\//g, '')
    const sizes: string[] = []
    for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
      const selectors = m[1]!.split(',').map((s) => s.trim())
      if (!selectors.some((s) => /^(?:html|:root)(?![\w-])/.test(s))) continue
      for (const d of m[2]!.matchAll(/(?:^|;)\s*font-size\s*:\s*([^;]+)/g)) sizes.push(d[1]!.trim())
    }
    expect(sizes).toEqual(['16px'])
  })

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

  // Règle des largeurs (#122, #133) : un formulaire qui contient le tableau des postes (MachinePicker,
  // directement ou par un composant de formulaire qui l'affiche) prend la largeur de lecture
  // `max-w-read` (1 080 px) ; un formulaire simple reste en `max-w-form` (760 px).
  describe('un formulaire avec le tableau des postes prend la largeur de lecture', () => {
    const uses = (source: string, tag: string) => new RegExp(`<${tag}[\\s/>]`).test(source)
    const pickerForms = files
      .filter((f) => f.includes('/app/components/') && uses(readFileSync(f, 'utf8'), 'MachinePicker'))
      .map((f) => f.split('/').pop()!.replace(/\.vue$/, ''))
    const pages = files
      .filter((f) => f.includes('/app/pages/'))
      .filter((f) => {
        const source = readFileSync(f, 'utf8')
        return ['MachinePicker', ...pickerForms].some((tag) => uses(source, tag))
      })
      .map((f) => [relative(root, f), f])

    it('les formulaires concernés sont bien repérés', () => {
      expect(pickerForms).toEqual(expect.arrayContaining(['ScheduledTaskForm', 'ExecutionLauncher']))
      expect(pages.map(([name]) => name)).toEqual(expect.arrayContaining([
        'app/pages/agent-updates/new.vue',
        'app/pages/deployments/new.vue',
        'app/pages/executions/new.vue',
        'app/pages/scheduled-tasks/new.vue',
        'app/pages/scheduled-tasks/[id].vue',
      ]))
    })

    it.each(pages)('%s', (_name, file) => {
      // Le gabarit seul : les commentaires du script citent `max-w-form` pour expliquer la règle.
      const template = readFileSync(file, 'utf8').split('<template>').slice(1).join('<template>')
      expect(template).toMatch(/\bmax-w-read\b/)
      expect(template.match(/\bmax-w-form\b/g) ?? []).toEqual([])
    })
  })
})
