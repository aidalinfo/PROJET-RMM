// @vitest-environment happy-dom
// Recette visuelle du 8/12 (#125), moitié « listes, fiches et téléphone » : règles vérifiables sans
// moteur de mise en page. Couleur du code de sortie et du bilan (règle F), fondu des barres d'onglets qui
// défilent (point 9), explorateur de fichiers au téléphone (point 6), filtres et « ⋯ » des journaux
// d'événements (point 4), choix de l'interpréteur et recherche d'appareils (point 19).
import { afterEach, describe, expect, it } from 'vitest'
import { defineComponent, h, withDirectives } from 'vue'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'

import fr from '../../i18n/locales/fr.json'

import EventLogViewer from '../../app/components/EventLogViewer.vue'
import ExecutionLauncher from '../../app/components/ExecutionLauncher.vue'
import FileBrowser from '../../app/components/FileBrowser.vue'
import ExecutionStatusPill from '../../app/components/ExecutionStatusPill.vue'
import RmmMoreMenu from '../../app/components/RmmMoreMenu.vue'
import { summaryParts } from '../../app/utils/execution-state'
import { resultSummary } from '../../app/utils/execution-result'
import { exitCodeIsError, resultIsError } from '../../app/utils/exit-code'
import { fadeEdges, vScrollFade } from '../../app/utils/scroll-fade'
import { fakeApi, json, me, route } from './support/fake-api'
import { missingKeys, mountWith, settle } from './support/mount'

afterEach(() => {
  expect(missingKeys).toEqual([])
  document.body.innerHTML = ''
})

describe('couleur du code de sortie (règle F)', () => {
  it('sans état calculé : seul un code différent de 0 est une erreur ; 0 et l’absence de code restent neutres', () => {
    expect(exitCodeIsError(2)).toBe(true)
    expect(exitCodeIsError(-1)).toBe(true)
    expect(exitCodeIsError(0)).toBe(false)
    expect(exitCodeIsError(null)).toBe(false)
    expect(exitCodeIsError(undefined)).toBe(false)
  })

  it('avec des codes de réussite déclarés, la couleur suit l’état calculé et non le chiffre', () => {
    expect(exitCodeIsError(3010, false)).toBe(false)
    expect(exitCodeIsError(0, true)).toBe(true)
    expect(exitCodeIsError(1603, true)).toBe(true)
  })

  it('colonne Résultat : rouge d’erreur dès qu’une machine a échoué', () => {
    expect(resultIsError({ total: 4, succeeded: 3, failed: 1, active: 0, offline: 0, queued: 0, cancelled: 0 })).toBe(true)
    expect(resultIsError({ total: 4, succeeded: 3, failed: 0, active: 0, offline: 1, queued: 0, cancelled: 0 })).toBe(false)
    expect(resultIsError(null)).toBe(false)
    expect(resultIsError(undefined)).toBe(false)
  })
})

describe('fondu des barres qui défilent (point 9)', () => {
  it('le fondu n’apparaît que du côté qui déborde', () => {
    expect(fadeEdges(0, 343, 343)).toEqual({ start: false, end: false })
    expect(fadeEdges(0, 343, 600)).toEqual({ start: false, end: true })
    expect(fadeEdges(120, 343, 600)).toEqual({ start: true, end: true })
    expect(fadeEdges(257, 343, 600)).toEqual({ start: true, end: false })
    // Défilement fractionnaire : 1 px de tolérance.
    expect(fadeEdges(256.5, 343, 600)).toEqual({ start: true, end: false })
  })

  it('`v-scroll-fade` pose la classe et suit le défilement', async () => {
    const Bar = defineComponent({ render: () => withDirectives(h('nav', { 'data-test': 'bar' }), [[vScrollFade]]) })
    const w = mount(Bar, { attachTo: document.body })
    const el = w.get('[data-test=bar]').element as HTMLElement
    expect(el.classList.contains('rmm-scroll-fade')).toBe(true)
    Object.defineProperty(el, 'clientWidth', { configurable: true, value: 343 })
    Object.defineProperty(el, 'scrollWidth', { configurable: true, value: 600 })
    el.scrollLeft = 0
    el.dispatchEvent(new Event('scroll'))
    expect(el.hasAttribute('data-fade-start')).toBe(false)
    expect(el.hasAttribute('data-fade-end')).toBe(true)
    el.scrollLeft = 257
    el.dispatchEvent(new Event('scroll'))
    expect(el.hasAttribute('data-fade-start')).toBe(true)
    expect(el.hasAttribute('data-fade-end')).toBe(false)
    w.unmount()
  })
})

const M = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const windowsMachine = {
  id: M,
  agent_id: 'ab'.repeat(32),
  group_id: 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee',
  hostname: 'PC-ACCUEIL-01',
  agent_version: '0.9.0',
  status: 'online',
  enrolled_at: '2026-11-01T10:00:00Z',
  os_family: 'windows',
  os_name: 'Windows 11 Pro',
}

function filesApi() {
  return fakeApi([
    me(['view_machines', 'manage_files']),
    route('GET', `/machines/${M}/files`, (_r, url) => {
      const path = url.searchParams.get('path')
      if (!path) return json({ result: 'listing', path: null, parent: null, truncated: false, skipped: 0, entries: [{ name: 'C:\\', path: 'C:\\', kind: 'directory', size: null, modified: null }, { name: 'D:\\', path: 'D:\\', kind: 'directory', size: null, modified: null }] })
      return json({ result: 'listing', path, parent: 'C:\\Users\\Public', truncated: false, skipped: 0, entries: [{ name: 'rapport.pdf', path: `${path}\\rapport.pdf`, kind: 'file', size: 2048, modified: '2026-12-08T10:00:00Z' }] })
    }),
  ])
}

describe('explorateur de fichiers au téléphone (#125, arbitrage 8)', () => {
  const load = async (w: ReturnType<typeof mountWith>, path: string) => {
    await (w.vm as unknown as { load(path: string): Promise<void> }).load(path)
    await settle()
  }

  it('fil d’Ariane raccourci en « … / dossier »', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await load(w, 'C:\\Users\\Public\\Documents')
    const crumbs = w.findAll('[data-test=files-crumb]')
    expect(crumbs.map((c) => c.text())).toEqual(['Racines', 'C:', 'Users', 'Public', 'Documents'])
    // Seul le dossier courant reste au téléphone, sans chevron devant lui : « … / Documents ».
    expect(crumbs.map((c) => c.classes().includes('max-sm:hidden'))).toEqual([true, true, true, true, false])
    const collapsed = w.get('[data-test=files-crumbs-collapsed]')
    expect(collapsed.text()).toBe('…')
    expect(collapsed.classes()).toContain('sm:hidden')
    expect(collapsed.attributes('aria-label')).toBe('Chemin complet : C:\\Users\\Public\\Documents')
    expect(collapsed.element.nextElementSibling?.textContent).toBe('/')
    // Un clic sur « … » remonte au niveau masqué juste au-dessus.
    await collapsed.trigger('click')
    await settle()
    expect(w.get('[data-test=files-crumbs]').text()).toContain('Public')
  })

  it('un chemin court n’est pas replié', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await load(w, 'C:\\')
    expect(w.find('[data-test=files-crumbs-collapsed]').exists()).toBe(false)
    expect(w.findAll('[data-test=files-crumb]').every((c) => !c.classes().includes('max-sm:hidden'))).toBe(true)
  })

  it('sans sélection : trois icônes de 44 px (Dossier parent, Rechercher, Envoyer des fichiers), le reste dans « ⋯ »', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await load(w, 'C:\\Users\\Public')
    expect(w.get('[data-test=files-actions]').classes()).toContain('max-sm:hidden')
    const bar = w.get('[data-test=files-phone-actions]')
    expect(bar.classes()).toContain('sm:hidden')
    expect(w.get('[data-test=files-up]').classes()).toEqual(expect.arrayContaining(['size-11', 'min-[960px]:size-[34px]']))
    for (const [test, name] of [['files-phone-search', 'Rechercher'], ['files-phone-upload', 'Envoyer des fichiers']]) {
      const button = bar.get(`[data-test=${test}]`)
      expect(button.classes()).toContain('size-11')
      expect(button.attributes('aria-label')).toBe(name)
    }
    const items = bar.findAll('[data-menu-item]').map((i) => i.attributes('data-menu-item'))
    expect(items).toEqual(['Nouveau dossier', 'Actualiser', 'Copier le chemin'])
    expect(bar.get('[data-test=files-more]').classes()).toContain('size-11')
    // Ni Télécharger ni Supprimer sans sélection.
    expect(bar.find('[data-test=files-phone-download]').exists()).toBe(false)
    expect(bar.find('[data-test=files-more-delete]').exists()).toBe(false)
  })

  it('avec une sélection : Télécharger et « ⋯ » (Supprimer, confirmé avant tout appel)', async () => {
    const fake = filesApi()
    const w = mountWith(FileBrowser, fake, { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await load(w, 'C:\\Users\\Public')
    await w.get('[data-test=files-row]').trigger('click')
    const bar = w.get('[data-test=files-phone-actions]')
    expect(bar.get('[data-test=files-phone-download]').text()).toBe('Télécharger')
    expect(bar.find('[data-test=files-phone-search]').exists()).toBe(false)
    const remove = bar.get('[data-test=files-more-delete]')
    expect(remove.attributes('data-danger')).toBe('true')
    await remove.trigger('click')
    await settle()
    // La confirmation s'ouvre ; rien n'est parti vers l'agent.
    expect(w.get('[data-test=modal]').text()).toContain('Supprimer')
    expect(fake.calls('POST', /\/files\/delete$/)).toHaveLength(0)
  })

  it('Rechercher filtre le dossier affiché ; Copier le chemin dit si le presse-papiers a refusé', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await load(w, 'C:\\Users\\Public')
    await w.get('[data-test=files-phone-search]').trigger('click')
    await w.get('[data-test=files-search-input]').setValue('zzz')
    expect(w.findAll('[data-test=files-row]')).toHaveLength(0)
    await w.get('[data-test=files-search-input]').setValue('RAPP')
    expect(w.findAll('[data-test=files-row]')).toHaveLength(1)

    const writeText = async () => {
      throw new Error('refusé')
    }
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    await w.get('[data-test=files-more-copyPath]').trigger('click')
    await settle()
    const notice = w.get('[data-test=files-copy-notice]')
    expect(notice.attributes('role')).toBe('alert')
    expect(notice.text()).toContain('Impossible de copier le chemin')
  })

  it('au bureau : Rechercher, Envoyer des fichiers, Nouveau dossier visibles ; le même « ⋯ » qu’au téléphone (#125)', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await load(w, 'C:\\Users\\Public')
    const bar = w.get('[data-test=files-actions]')
    expect(bar.findAll('button[data-test^="files-"]').map((b) => b.text()).slice(0, 3)).toEqual(['Rechercher', 'Envoyer des fichiers', 'Nouveau dossier'])
    expect(w.find('[data-test=files-up]').exists()).toBe(true)
    const items = bar.get('[data-test=files-desktop-more-menu]').findAll('[data-menu-item]').map((i) => i.attributes('data-menu-item'))
    expect(items).toEqual(['Actualiser', 'Copier le chemin'])
  })

  it('au bureau aussi, la recherche est dans la barre d’outils, avec son libellé', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await load(w, 'C:\\Users\\Public')
    const button = w.get('[data-test=files-actions] [data-test=files-search]')
    expect(button.text()).toBe('Rechercher')
    await button.trigger('click')
    expect(button.attributes('aria-pressed')).toBe('true')
    await w.get('[data-test=files-search-input]').setValue('RAPP')
    expect(w.findAll('[data-test=files-row]')).toHaveLength(1)
  })
})

describe('journaux d’événements au téléphone (#125, arbitrages 5 et 6)', () => {
  const LOGS = `/machines/${M}/event-logs`
  const api = () => fakeApi([me(['read_event_logs']), route('GET', LOGS, () => json({ records: [], next_cursor: null, page_size: 50 }))])

  it('« Journal : Système ▾ » en tête, comme navigation ; le niveau est le seul filtre visible, à toutes les largeurs', async () => {
    const fake = api()
    const w = mountWith(EventLogViewer, fake, { machineId: M })
    await settle()
    // Le journal : navigation en tête, pas un filtre.
    const nav = w.get('[data-test=log-nav]')
    expect(nav.text()).toContain('Journal :')
    const log = w.get<HTMLSelectElement>('[data-test=log-select]')
    expect(log.element.value).toBe('system')
    expect(log.element.closest('.max-sm\\:hidden, .sm\\:hidden')).toBeNull()
    await log.setValue('application')
    await settle()
    expect(new URL(fake.calls('GET', LOGS).at(-1)!.url).searchParams.get('log')).toBe('application')
    // Le niveau, à côté de « Filtres », visible au bureau comme au téléphone.
    const select = w.get<HTMLSelectElement>('[data-test=level-select]')
    expect(select.element.closest('.max-sm\\:hidden, .sm\\:hidden')).toBeNull()
    expect(select.findAll('option')[0]!.text()).toBe('Tous les niveaux')
    const toggle = w.get('[data-test=filters-toggle]')
    expect(toggle.element.closest('.max-sm\\:hidden, .sm\\:hidden')).toBeNull()
    expect(toggle.element.closest('[data-test=filters]')!.parentElement).toBe(select.element.parentElement)
    // Les autres filtres sont dans « Filtres », fermé par défaut à toutes les largeurs.
    const panel = w.get('[data-test=filters-panel]')
    expect(panel.classes()).toContain('hidden')
    await select.setValue('error')
    await settle()
    expect(new URL(fake.calls('GET', LOGS).at(-1)!.url).searchParams.get('levels')).toBe('error')
    // Le niveau est visible : il ne compte pas sur « Filtres ».
    expect(toggle.text()).toBe('Filtres')
    await toggle.trigger('click')
    expect(panel.classes()).not.toContain('hidden')
  })

  it('chaque filtre posé devient une étiquette retirable d’un clic, comptée sur « Filtres »', async () => {
    const w = mountWith(EventLogViewer, api(), { machineId: M })
    await settle()
    await w.get('[data-test=providers]').setValue('Service Control Manager')
    await w.get('[data-test=event-ids]').setValue('7036')
    await w.get('[data-test=apply]').trigger('click')
    await settle()
    expect(w.get('[data-test=filters-toggle]').text()).toBe('Filtres (2)')
    // Étiquettes à toutes les largeurs, sous la barre de filtres.
    expect(w.get('[data-test=filter-chips]').element.closest('.sm\\:hidden')).toBeNull()
    const chips = w.findAll('[data-chip]')
    expect(chips.map((c) => c.text())).toEqual(['Source : Service Control Manager', 'Identifiant : 7036'])
    expect(chips[0]!.attributes('aria-label')).toBe('Retirer le filtre « Source : Service Control Manager »')
    await chips[0]!.trigger('click')
    await settle()
    expect(w.findAll('[data-chip]').map((c) => c.attributes('data-chip'))).toEqual(['eventIds'])
    expect(w.get('[data-test=filters-toggle]').text()).toBe('Filtres (1)')
  })

  it('« ⋯ » est le menu commun : 24 h d’erreurs et exports', async () => {
    const w = mountWith(EventLogViewer, api(), { machineId: M })
    await settle()
    expect(w.get('[data-test=secondary-actions]').classes()).toContain('max-sm:hidden')
    const items = w.get('[data-test=more-actions-menu]').findAll('[data-menu-item]').map((i) => i.attributes('data-menu-item'))
    expect(items).toEqual(['Erreurs des dernières 24 h', 'Exporter en CSV', 'Exporter en JSON'])
  })
})

describe('« Exécuter un script » au téléphone (point 19)', () => {
  it('interpréteurs deux par ligne (« Bash » jamais seul), recherche d’appareils sur toute la ligne', async () => {
    const fake = fakeApi([me(['view_machines', 'run_commands']), route('GET', '/machines', () => json({ items: [windowsMachine], total: 1, next_offset: null })), route('GET', '/scripts', () => json({ items: [], next_offset: null }))])
    const w = mountWith(ExecutionLauncher, fake, {})
    await settle()
    const choice = w.get('[data-test=shell-choice]')
    expect(choice.classes()).toEqual(expect.arrayContaining(['max-sm:grid', 'max-sm:grid-cols-2', 'max-sm:self-stretch']))
    expect(choice.findAll('[data-shell]')).toHaveLength(4)
    const search = w.get('input[type=search]').element.closest('label')!
    expect(search.classList.contains('max-sm:basis-full')).toBe(true)
    expect(search.parentElement!.classList.contains('max-sm:flex-wrap')).toBe(true)
  })
})

describe('menu « ⋯ » commun (#125, arbitrage 5)', () => {
  const stubs = {
    RmmIcon: true,
    UIcon: true,
    NuxtLink: defineComponent({ props: { to: String }, setup: (p, { slots }) => () => h('a', { href: p.to }, slots.default?.()) }),
    UDrawer: defineComponent({ name: 'UDrawer', props: { direction: String, title: String, open: Boolean }, setup: (p, { slots }) => () => h('div', { 'data-drawer': p.direction }, [slots.default?.(), slots.body?.()]) }),
    UDropdownMenu: defineComponent({ name: 'UDropdownMenu', props: { items: Array }, setup: (_p, { slots }) => () => h('div', { 'data-dropdown': '' }, slots.default?.()) }),
  }
  const items = [
    { label: 'Renvoyer', test: 'item-a', onSelect: () => (chosen = 'a') },
    { label: 'Supprimer', danger: true, test: 'item-b', onSelect: () => (chosen = 'b') },
  ]
  let chosen = ''
  const mountMenu = (phone: boolean) => {
    Object.defineProperty(window, 'matchMedia', {
      configurable: true,
      value: (query: string) => ({ matches: phone && query === '(max-width: 639.98px)', media: query, addEventListener: () => {}, removeEventListener: () => {} }),
    })
    const i18n = createI18n({ legacy: false, locale: 'fr', messages: { fr } })
    return mount(RmmMoreMenu, { props: { items }, global: { plugins: [i18n], stubs } })
  }

  it('au bureau, menu flottant ; sous 640 px, panneau depuis le bas', async () => {
    const desktop = mountMenu(false)
    await settle()
    expect(desktop.find('[data-dropdown]').exists()).toBe(true)
    expect(desktop.get('[data-test=more-actions]').attributes('data-menu')).toBe('dropdown')

    const phone = mountMenu(true)
    await settle()
    expect(phone.get('[data-drawer]').attributes('data-drawer')).toBe('bottom')
    expect(phone.get('[data-test=more-actions]').attributes('data-menu')).toBe('sheet')
    const remove = phone.get('[data-test=item-b]')
    expect(remove.classes()).toContain('text-(--err)')
    await remove.trigger('click')
    expect(chosen).toBe('b')
  })

})

describe('bilan d’une exécution dans la liste (#125, arbitrages 1 et 2)', () => {
  it('même ordre que le résumé du détail : réussis, échecs, en cours, en attente, non exécutés, annulés', () => {
    const all = { total: 12, succeeded: 2, failed: 2, active: 4, offline: 2, queued: 2, cancelled: 2 }
    expect(resultSummary(all).segments.map((s) => s.kind)).toEqual(['succeeded', 'failed', 'running', 'waitingOffline', 'notRunOffline', 'cancelled'])
    const detail = summaryParts({ total: 12, active: 4, queued: 2, done: 8, succeeded: 2, failed: 2, offline: 2, cancelled: 2 }).map((p) => p.kind)
    expect(detail).toEqual(['succeeded', 'failed', 'running', 'waiting', 'notRun', 'cancelled'])
  })

  it('annulée : hors des échecs, en gris ; tout annulé, le bilan dit « Annulée »', () => {
    expect(resultSummary({ total: 3, succeeded: 1, failed: 1, active: 0, offline: 0, queued: 0, cancelled: 1 }).segments.map((s) => [s.kind, s.count, s.tone])).toEqual([
      ['succeeded', 1, 'neutral'],
      ['failed', 1, 'err'],
      ['cancelled', 1, 'neutral'],
    ])
    expect(resultSummary({ total: 3, succeeded: 1, failed: 1, active: 0, offline: 0, queued: 0, cancelled: 1 }).allCancelled).toBe(false)
    expect(resultSummary({ total: 2, succeeded: 0, failed: 0, active: 0, offline: 0, queued: 0, cancelled: 2 }).allCancelled).toBe(true)
    expect(resultSummary({ total: 0, succeeded: 0, failed: 0, active: 0, offline: 0, queued: 0, cancelled: 0 }).allCancelled).toBe(false)
  })

  const kinds = (c: Parameters<typeof resultSummary>[0]) => resultSummary(c).segments.map((s) => [s.kind, s.count, s.tone])

  it('pas terminée : pastille « En cours », « 2/4 réussis · 1 échec · 1 en cours » ; un compte à zéro ne s’affiche pas', () => {
    const summary = resultSummary({ total: 4, succeeded: 2, failed: 1, active: 1, offline: 0, queued: 0, cancelled: 0 })
    expect(summary.running).toBe(true)
    expect(kinds({ total: 4, succeeded: 2, failed: 1, active: 1, offline: 0, queued: 0, cancelled: 0 })).toEqual([
      ['succeeded', 2, 'neutral'],
      ['failed', 1, 'err'],
      ['running', 1, 'neutral'],
    ])
    expect(kinds({ total: 3, succeeded: 3, failed: 0, active: 0, offline: 0, queued: 0, cancelled: 0 })).toEqual([['succeeded', 3, 'neutral']])
    expect(resultSummary({ total: 3, succeeded: 3, failed: 0, active: 0, offline: 0, queued: 0, cancelled: 0 }).running).toBe(false)
  })

  it('hors ligne : avertissement, jamais rouge ; « en attente » si elle partira au retour, « non exécuté » sinon', () => {
    expect(kinds({ total: 5, succeeded: 1, failed: 0, active: 3, offline: 1, queued: 2, cancelled: 0 })).toEqual([
      ['succeeded', 1, 'neutral'],
      ['running', 1, 'neutral'],
      ['waitingOffline', 2, 'warn'],
      ['notRunOffline', 1, 'warn'],
    ])
    // Seules restent des machines en attente de leur retour : plus de pastille « En cours ».
    expect(resultSummary({ total: 1, succeeded: 0, failed: 0, active: 1, offline: 0, queued: 1, cancelled: 0 }).running).toBe(false)
    expect(resultSummary({ total: 2, succeeded: 0, failed: 0, active: 2, offline: 0, queued: 1, cancelled: 0 }).running).toBe(true)
  })

  it('la somme des segments (réussies comprises) égale le total ; `queued` absent (API plus ancienne) : rien en attente', () => {
    for (const c of [
      { total: 9, succeeded: 2, failed: 3, active: 3, offline: 1, queued: 1, cancelled: 0 },
      { total: 4, succeeded: 0, failed: 0, active: 0, offline: 4, queued: 0, cancelled: 0 },
      { total: 2, succeeded: 1, failed: 0, active: 1, offline: 0 },
    ]) {
      expect(resultSummary(c).segments.reduce((n, s) => n + s.count, 0)).toBe(c.total)
    }
    expect(kinds({ total: 2, succeeded: 1, failed: 0, active: 1, offline: 0 })).toEqual([['succeeded', 1, 'neutral'], ['running', 1, 'neutral']])
  })
})

describe('pastille d’une machine hors ligne (#125, arbitrage 2)', () => {
  it('« En attente : hors ligne » et « Non exécuté : hors ligne » en avertissement, jamais en rouge', async () => {
    for (const [status, label, state] of [
      ['queued', 'En attente : hors ligne', 'waiting_offline'],
      ['offline', 'Non exécuté : hors ligne', 'not_run_offline'],
    ]) {
      const w = mountWith(ExecutionStatusPill, fakeApi([]), { status, exitCode: null })
      const pill = w.get('[data-status]')
      expect(pill.text()).toBe(label)
      expect(pill.attributes('data-state')).toBe(state)
      expect(pill.classes()).toContain('text-(--warn)')
      expect(pill.classes().join(' ')).not.toMatch(/--err/)
    }
    // Un échec reste rouge.
    const failed = mountWith(ExecutionStatusPill, fakeApi([]), { status: 'completed', exitCode: 2 })
    expect(failed.get('[data-status]').classes()).toContain('text-(--err)')
    // Délai dépassé : un échec, en rouge ; l'orange est réservé aux machines hors ligne.
    const timedOut = mountWith(ExecutionStatusPill, fakeApi([]), { status: 'timed_out', exitCode: null }).get('[data-status]')
    expect(timedOut.text()).toBe('Échec : délai dépassé')
    expect(timedOut.classes()).toContain('text-(--err)')
    expect(timedOut.attributes('data-state')).toBe('failed')
    // Annulé : gris, ni réussi ni en échec.
    const cancelled = mountWith(ExecutionStatusPill, fakeApi([]), { status: 'cancelled', exitCode: null }).get('[data-status]')
    expect(cancelled.text()).toBe('Annulé')
    expect(cancelled.attributes('data-state')).toBe('cancelled')
    expect(cancelled.classes().join(' ')).not.toMatch(/--err|--warn/)
  })
})
