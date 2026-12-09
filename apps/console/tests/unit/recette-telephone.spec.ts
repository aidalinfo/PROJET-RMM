// @vitest-environment happy-dom
// Recette visuelle du 8/12 (#125), moitié « listes, fiches et téléphone » : règles vérifiables sans
// moteur de mise en page. Couleur du code de sortie et du bilan (règle F), fondu des barres d'onglets qui
// défilent (point 9), explorateur de fichiers au téléphone (point 6), filtres et « ⋯ » des journaux
// d'événements (point 4), choix de l'interpréteur et recherche d'appareils (point 19).
import { afterEach, describe, expect, it } from 'vitest'
import { defineComponent, h, withDirectives } from 'vue'
import { mount } from '@vue/test-utils'

import EventLogViewer from '../../app/components/EventLogViewer.vue'
import ExecutionLauncher from '../../app/components/ExecutionLauncher.vue'
import FileBrowser from '../../app/components/FileBrowser.vue'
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
    expect(resultIsError({ total: 4, succeeded: 3, failed: 1, active: 0, offline: 0, queued: 0 })).toBe(true)
    expect(resultIsError({ total: 4, succeeded: 3, failed: 0, active: 0, offline: 1, queued: 0 })).toBe(false)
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

describe('explorateur de fichiers au téléphone (point 6)', () => {
  it('le chemin est replié par le début : « … » puis les deux derniers niveaux', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await (w.vm as unknown as { load(path: string): Promise<void> }).load('C:\\Users\\Public\\Documents')
    await settle()
    const crumbs = w.findAll('[data-test=files-crumb]')
    // Racines › C:\ › Users › Public › Documents
    expect(crumbs.map((c) => c.text())).toEqual(['Racines', 'C:', 'Users', 'Public', 'Documents'])
    expect(crumbs.map((c) => c.classes().includes('max-sm:hidden'))).toEqual([true, true, true, false, false])
    const collapsed = w.get('[data-test=files-crumbs-collapsed]')
    expect(collapsed.text()).toBe('…')
    expect(collapsed.classes()).toContain('sm:hidden')
    expect(collapsed.attributes('aria-label')).toBe('Chemin complet : C:\\Users\\Public\\Documents')
  })

  it('un chemin court n’est pas replié', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    await (w.vm as unknown as { load(path: string): Promise<void> }).load('C:\\')
    await settle()
    expect(w.find('[data-test=files-crumbs-collapsed]').exists()).toBe(false)
    expect(w.findAll('[data-test=files-crumb]').every((c) => !c.classes().includes('max-sm:hidden'))).toBe(true)
  })

  it('barre d’actions : icônes de 44 px avec un nom accessible, le reste derrière « ⋯ »', async () => {
    const w = mountWith(FileBrowser, filesApi(), { machine: windowsMachine, apiBase: '', getToken: async () => 'x' })
    await settle()
    for (const key of ['upload', 'download']) {
      const button = w.get(`[data-test=files-${key}]`)
      expect(button.attributes('data-phone')).toBe('icon')
      expect(button.classes()).toEqual(expect.arrayContaining(['max-sm:size-11', 'max-sm:px-0']))
      expect(button.attributes('aria-label')).toBeTruthy()
      expect(button.get('span').classes()).toContain('max-sm:sr-only')
    }
    expect(w.get('[data-test=files-upload]').attributes('aria-label')).toBe('Téléverser')
    for (const key of ['newFolder', 'delete']) expect(w.get(`[data-test=files-${key}]`).classes()).toContain('max-sm:hidden')
    const more = w.get('[data-test=files-more]')
    expect(more.classes()).toEqual(expect.arrayContaining(['sm:hidden', 'size-11']))
    expect(more.attributes('aria-label')).toBe('Plus d’actions')
    expect(more.attributes('aria-expanded')).toBe('false')
    await more.trigger('click')
    expect(more.attributes('aria-expanded')).toBe('true')
    for (const key of ['newFolder', 'delete']) {
      const button = w.get(`[data-test=files-${key}]`)
      expect(button.classes()).not.toContain('max-sm:hidden')
      expect(button.classes()).toContain('max-sm:h-11')
    }
    // Remonter d'un dossier : 44 px aussi.
    expect(w.get('[data-test=files-up]').classes()).toContain('max-sm:size-11')
  })
})

describe('journaux d’événements au téléphone (point 4)', () => {
  const LOGS = `/machines/${M}/event-logs`
  const api = () => fakeApi([me(['read_event_logs']), route('GET', LOGS, () => json({ records: [], next_cursor: null, page_size: 50 }))])

  it('les filtres passent dans le panneau « Filtres », les actions secondaires dans « ⋯ »', async () => {
    const w = mountWith(EventLogViewer, api(), { machineId: M })
    await settle()
    const panel = w.get('[data-test=filters-panel]')
    const actions = w.get('[data-test=secondary-actions]')
    expect(panel.classes()).toContain('max-sm:hidden')
    expect(actions.classes()).toContain('max-sm:hidden')
    // Le choix du journal reste visible.
    expect(w.get('[data-log=system]').element.closest('.max-sm\\:hidden')).toBeNull()
    const toggle = w.get('[data-test=filters-toggle]')
    expect(toggle.text()).toBe('Filtres')
    await toggle.trigger('click')
    expect(toggle.attributes('aria-expanded')).toBe('true')
    expect(panel.classes()).not.toContain('max-sm:hidden')
    // Un filtre posé est compté sur le bouton.
    await w.get('[data-level-filter=error]').trigger('click')
    await settle()
    expect(toggle.text()).toBe('Filtres (1)')
    const more = w.get('[data-test=more-actions]')
    expect(more.attributes('aria-label')).toBe('Plus d’actions')
    await more.trigger('click')
    expect(actions.classes()).not.toContain('max-sm:hidden')
    expect(actions.find('[data-test=last-day]').exists()).toBe(true)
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
