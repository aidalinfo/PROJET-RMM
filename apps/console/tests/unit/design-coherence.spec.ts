// Garde-fous de la recette design du 8 décembre 2026 (#125), lus dans les sources : un seul modèle d'état
// d'erreur, bouton principal en haut à droite de l'en-tête, pas de sous-menu « Paquets » dans la barre
// latérale.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'

import { describe, expect, it } from 'vitest'

const root = new URL('../../', import.meta.url).pathname
const read = (path: string) => readFileSync(join(root, path), 'utf8')

function vueFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return vueFiles(p)
    return p.endsWith('.vue') ? [p] : []
  })
}

describe('états d’erreur (point 10)', () => {
  // Seul ErrorState porte « Réessayer » ; le suivi d'une exécution choisit entre « Reprendre » et
  // « Réessayer » qu'il passe à ErrorState. La page d'erreur a le sien.
  const ALLOWED = ['app/components/ErrorState.vue', 'app/components/ExecutionLive.vue', 'app/error.vue']

  it('« Réessayer » ne sert que dans ErrorState (et les bandeaux en ligne)', () => {
    const offenders = vueFiles(join(root, 'app'))
      .map((f) => relative(root, f))
      .filter((f) => !ALLOWED.includes(f) && /common\.retry/.test(read(f)))
    expect(offenders).toEqual([])
  })

  it('les bandeaux dans le flux (exécution en direct, journal) suivent le modèle ErrorState (arbitrage du 9/12)', () => {
    for (const [file, test] of [['app/components/ExecutionLive.vue', 'stream-error'], ['app/components/EventLogViewer.vue', 'load-error']]) {
      const source = read(file)
      expect(source).toMatch(new RegExp(`<ErrorState[^>]*data-test="${test}"`))
      // À sa place, sous la sortie ou la liste déjà affichée.
      expect(source.indexOf('class="rmm-card')).toBeLessThan(source.indexOf(`data-test="${test}"`))
    }
    expect(read('app/components/ExecutionLive.vue')).toContain("t('executions.live.resume')")
  })

  it('ErrorState : icône, titre, puis bouton en dessous', () => {
    const source = read('app/components/ErrorState.vue')
    expect(source).toMatch(/flex flex-col items-center/)
    expect(source.indexOf('data-test="error-icon"')).toBeLessThan(source.indexOf('data-test="error-title"'))
    expect(source.indexOf('data-test="error-title"')).toBeLessThan(source.indexOf('data-test="error-retry"'))
  })
})

describe('bouton principal en haut à droite (point 12)', () => {
  const PAGES: [string, RegExp][] = [
    ['app/pages/executions/index.vue', /rmm-btn--primary/],
    ['app/pages/scripts/index.vue', /rmm-btn--primary[^>]*data-test="new-script"/],
    ['app/pages/scheduled-tasks/index.vue', /rmm-btn--primary/],
    ['app/pages/devices/enrollment.vue', /rmm-btn--primary/],
    ['app/pages/devices/index.vue', /rmm-btn--primary/],
  ]

  it.each(PAGES)('%s : le bouton principal est dans l’en-tête `rmm-page-head`', (file, primary) => {
    const source = read(file)
    const start = source.indexOf('class="rmm-page-head"')
    expect(start).toBeGreaterThan(0)
    // Fin de l'en-tête : sa balise fermante, au niveau des blocs de la page.
    const head = source.slice(start, source.indexOf('\n    </div>', start))
    expect(head).toMatch(primary)
  })

  it('Bibliothèque : la page affiche « Nouveau script », la bibliothèque masque le sien', () => {
    expect(read('app/pages/scripts/index.vue')).toMatch(/<ScriptLibrary ref="library" new-in-header/)
    expect(read('app/components/ScriptLibrary.vue')).toMatch(/v-if="canManage && !props\.newInHeader"[^>]*data-test="new-script"/)
  })

  it('Appareils : un seul bouton principal, le reste dans « ⋯ »', () => {
    const source = read('app/pages/devices/index.vue')
    const start = source.indexOf('class="rmm-page-head"')
    const head = source.slice(start, source.indexOf('\n    </div>', start))
    expect(head.match(/rmm-btn/g)).toEqual(['rmm-btn', 'rmm-btn'])
    // Menu « ⋯ » commun (#125, arbitrage 5) : `RmmMoreMenu`, son déclencheur porte `more-actions`.
    expect(head).toContain('<RmmMoreMenu :items="moreItems" />')
    expect(head).not.toContain('to="/devices/software"')
    expect(source).toMatch(/moreItems[\s\S]*software\.action[\s\S]*enrollment\.tokensAction[\s\S]*devices\.export/)
  })

  it('Jetons : « Ajouter un téléphone Android » à côté du principal au bureau, dans « ⋯ » sous 640 px', () => {
    const source = read('app/pages/devices/enrollment.vue')
    // `!` : `.rmm-btn` est hors couche et gagnait sur `hidden` (bouton resté visible à 390 px, lot 4).
    expect(source).toMatch(/class="rmm-btn max-sm:hidden!" data-test="add-android"/)
    expect(source).toMatch(/<RmmMoreMenu :items="moreItems" trigger-class="[^"]*min-\[640px\]:hidden!"/)
    expect(source).toMatch(/moreItems = computed<MoreMenuItem\[\]>\(\(\) => \[\s*\{ label: t\('enrollment\.android\.add'\)/)
  })

  it('au téléphone : actions sous le titre (le titre reste en tête, écart P), à gauche, pas en pleine largeur', () => {
    const css = read('app/assets/css/main.css')
    const phone = css.slice(css.indexOf('@media (max-width: 639.98px)', css.indexOf('.rmm-page-head {')))
    const block = phone.slice(0, phone.indexOf('\n}\n') + 2)
    expect(block).toContain('flex-direction: column')
    expect(block).toMatch(/\.rmm-page-head > :not\(:first-child\) \{\s*align-self: flex-start;/)
    // Recette du 9/12, écart P : « Nouvelle exécution » sous le titre, jamais au-dessus.
    expect(block).not.toMatch(/order:\s*-1/)
    expect(block).not.toContain('width: 100%')
  })

  it('l’en-tête garde les actions en haut, sans les renvoyer sous le titre au bureau', () => {
    const css = read('app/assets/css/main.css')
    const rule = css.slice(css.indexOf('.rmm-page-head {'), css.indexOf('}', css.indexOf('.rmm-page-head {')))
    expect(rule).toContain('align-items: flex-start')
    expect(rule).toContain('justify-content: space-between')
    expect(rule).not.toContain('flex-wrap: wrap')
    expect(css).toMatch(/\.rmm-page-head > :first-child \{\s*flex: 1 1 0;\s*min-width: 0;/)
  })
})

describe('barre latérale (point 18)', () => {
  it('« Paquets » n’a plus de sous-menu : ses onglets suffisent', () => {
    const layout = read('app/layouts/default.vue')
    expect(layout).not.toMatch(/children/)
    expect(layout).toMatch(/key: 'packages'[^\n]*also: \['\/deployments', '\/maintenance-windows', '\/agent-updates'\] \}/)
  })

  it('« Paramètres » mène à /settings (liste au téléphone, profil au bureau)', () => {
    expect(read('app/layouts/default.vue')).toContain("{ key: 'settings', icon: 'settings', to: '/settings' }")
  })
})

describe('menu « ⋯ » (#125, arbitrage 5)', () => {
  it('un seul modèle : aucun écran ne pose de « ⋯ » à la main, tous passent par RmmMoreMenu', () => {
    const offenders = vueFiles(join(root, 'app'))
      .map((f) => relative(root, f))
      .filter((f) => f !== 'app/components/RmmMoreMenu.vue' && /more-horiz/.test(read(f)))
    expect(offenders).toEqual([])
  })
})

// « Supprimer » jamais en icône seule (#125, arbitrage de la designeuse) : une corbeille porte toujours son
// libellé, ou Supprimer est dans le « ⋯ » de la ligne. Seule exception, la croix « × » pour annuler sans
// perte (retirer une étiquette, une ligne non enregistrée).
describe('Supprimer jamais en icône seule', () => {
  it('aucun bouton ne contient une corbeille sans libellé', () => {
    const offenders: string[] = []
    for (const file of vueFiles(join(root, 'app'))) {
      const src = readFileSync(file, 'utf8')
      if (/<RmmIcon name="delete"[^>]*\/>\s*<\/(button|NuxtLink)>/.test(src)) offenders.push(file)
    }
    expect(offenders).toEqual([])
  })
})
