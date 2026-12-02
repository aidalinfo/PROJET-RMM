// @vitest-environment happy-dom
// Aide de la console (ADR 0016) : chaque page existe dans chaque langue de la console ; les commandes
// montrées en exemple par l'aide sont exactement celles que génère « Ajouter un appareil »
// (utils/install-command.ts) pour une adresse et une empreinte d'exemple, sans quoi elles divergeraient
// à la première modification ; le rendu ne crée aucun élément à partir du texte des pages.
import { type Block, INSTALL_GUIDES, parseUserDoc, plainText, USER_DOC_GROUPS, USER_DOC_META, USER_DOC_PAGES } from '@rmm/user-docs'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import UserDocBlocks from '../../app/components/UserDocBlocks.vue'
import UserDocSections from '../../app/components/UserDocSections.vue'
import en from '../../i18n/locales/en.json'
import fr from '../../i18n/locales/fr.json'
import { buildTargetInstallCommand, buildVerifyCommand, INSTALL_TARGETS, type InstallOs } from '../../app/utils/install-command'
import { readMinutes, searchUserDocs, userDoc, userDocIndex, userDocLocale, userDocPath, userDocSections } from '../../app/utils/user-docs'
import { fakeApi } from './support/fake-api'
import { missingKeys, mountWith } from './support/mount'

/** Valeurs des exemples de l'aide (`content/<langue>/*.md`). */
const EXAMPLE = { agent_url: 'wss://agents.example.com', server_cert_fingerprint: '0123456789abcdef'.repeat(4) }
const LOCALES = { fr, en } as const

function codeBlocks(blocks: readonly Block[]): Extract<Block, { type: 'code' }>[] {
  return blocks.flatMap((b) => (b.type === 'code' ? [b] : b.type === 'callout' ? codeBlocks(b.blocks) : []))
}

describe('pages de l’aide dans la console', () => {
  it.each(Object.keys(LOCALES))('%s : toutes les pages du catalogue, avec titre', (locale) => {
    const index = userDocIndex(locale)
    expect(index.map((p) => p.slug)).toEqual([...USER_DOC_PAGES])
    for (const page of index) expect(page.title).not.toBe('')
  })

  it('page inconnue : null ; langue inconnue : français', () => {
    expect(userDoc('fr', 'inconnue')).toBeNull()
    expect(userDoc('fr', '../secret')).toBeNull()
    expect(userDocLocale('de')).toBe('fr')
    expect(userDoc('de', 'windows')?.title).toBe(userDoc('fr', 'windows')?.title)
  })

  it('route d’une page, avec ancre', () => {
    expect(userDocPath('linux')).toBe('/help/linux')
    expect(userDocPath('macos', 'tcc')).toBe('/help/macos#tcc')
  })

  it('un guide d’installation par système proposé à l’installation', () => {
    const systems = new Set<InstallOs>(INSTALL_TARGETS.map((x) => x.os))
    for (const os of systems) expect(USER_DOC_PAGES).toContain(INSTALL_GUIDES[os])
  })
})

describe('commandes d’exemple de l’aide = commandes de la console', () => {
  const cases = Object.entries(LOCALES).flatMap(([locale, messages]) =>
    USER_DOC_PAGES.flatMap((slug) => codeBlocks(userDoc(locale, slug)!.blocks).map((block) => [`${locale}/${slug}`, block, messages.enrollment.install.tokenPrompt] as const)),
  )
  const install = cases.filter(([, block]) => block.meta['rmm-install'])
  const verify = cases.filter(([, block]) => block.meta['rmm-verify'])

  it('chaque système a son exemple de commande dans chaque langue', () => {
    expect(new Set(install.map(([where, block]) => `${where.split('/')[0]} ${INSTALL_TARGETS.find((x) => x.key === block.meta['rmm-install'])?.os}`))).toEqual(
      new Set(Object.keys(LOCALES).flatMap((locale) => ['windows', 'linux', 'macos'].map((os) => `${locale} ${os}`))),
    )
  })

  it.each(install)('%s : installation %#', (_where, block, tokenPrompt) => {
    const target = INSTALL_TARGETS.find((x) => x.key === block.meta['rmm-install'])
    expect(target, block.meta['rmm-install']).toBeDefined()
    expect(block.text).toBe(buildTargetInstallCommand(EXAMPLE, target!, block.meta.file ?? null, tokenPrompt))
  })

  it.each(verify)('%s : vérification de l’empreinte %#', (_where, block) => {
    expect(block.text).toBe(buildVerifyCommand(block.meta['rmm-verify'] as InstallOs, block.meta.file!))
  })
})

describe('UserDocBlocks', () => {
  beforeEach(() => {
    missingKeys.length = 0
    document.body.innerHTML = ''
  })
  afterEach(() => {
    expect(missingKeys).toEqual([])
  })

  const render = (source: string) => {
    const { doc, errors } = parseUserDoc(source)
    return { w: mountWith(UserDocBlocks, fakeApi([]), { blocks: doc.blocks }), errors }
  }

  it('titres avec ancre, listes, code, encadré', () => {
    const { w, errors } = render('# T\n\n## Étape 1\n\n- a **b**\n\n```sh\necho <b>x</b>\n```\n\n> [!WARNING]\n> Attention.\n')
    expect(errors).toEqual([])
    expect(w.find('h2#etape-1').text()).toBe('Étape 1')
    expect(w.find('ul li strong').text()).toBe('b')
    expect(w.find('[data-test="doc-code"] pre').text()).toBe('echo <b>x</b>')
    expect(w.find('[data-test="doc-code"] b').exists()).toBe(false)
    expect(w.find('[data-test="doc-callout-warning"]').text()).toContain('Attention.')
  })

  it('liens : page de l’aide, ancre, https dans un nouvel onglet', () => {
    const { w } = render('# T\n\n[L](./linux.md) [A](#etape-2) [S](https://example.com/x)\n')
    const links = w.findAll('a')
    expect(links.map((a) => a.attributes('href'))).toEqual(['/help/linux', '#etape-2', 'https://example.com/x'])
    expect(links[2]!.attributes('target')).toBe('_blank')
    expect(links[2]!.attributes('rel')).toBe('noopener noreferrer')
  })

  it('HTML et liens refusés : du texte, aucun élément ni lien', () => {
    const { w, errors } = render('# T\n\n<script>alert(1)</script><img src=x onerror=alert(1)> [x](javascript:alert)\n')
    expect(errors).toHaveLength(1)
    expect(w.find('script').exists()).toBe(false)
    expect(w.find('img').exists()).toBe(false)
    expect(w.find('a').exists()).toBe(false)
    expect(w.text()).toContain('<script>alert(1)</script>')
  })
})

describe('présentation de l’aide (maquette « Aide »)', () => {
  it('chaque rubrique a au moins une page ; le dépannage est repliable', () => {
    for (const group of USER_DOC_GROUPS) expect(USER_DOC_PAGES.some((slug) => USER_DOC_META[slug].group === group), group).toBe(true)
    expect(USER_DOC_META.troubleshooting.layout).toBe('faq')
    for (const os of ['windows', 'linux', 'macos', 'android'] as const) expect(USER_DOC_META[INSTALL_GUIDES[os]].group).toBe('install')
  })

  it('sections : ancres gardées, numéro d’étape extrait, sommaire retiré de l’introduction', () => {
    const { doc } = parseUserDoc('# T\n\nSommaire.\n\nIntro.\n\n## Prérequis\n\n- a\n\n## Étape 1 : télécharger `x`\n\n### Détail\n\n> [!NOTE]\n> N.\n\n## Step 2: check\n')
    const { intro, sections } = userDocSections(doc)
    expect(intro).toEqual([{ type: 'paragraph', children: [{ type: 'text', text: 'Intro.' }] }])
    expect(sections.map((s) => [s.id, s.step, plainText(s.title)])).toEqual([
      ['prerequis', null, 'Prérequis'],
      ['etape-1-telecharger-x', 1, 'Télécharger x'],
      ['step-2-check', 2, 'Check'],
    ])
    expect(sections[1]!.blocks.map((b) => b.type)).toEqual(['heading', 'callout'])
  })

  it.each(Object.keys(LOCALES))('%s : chaque page a des sections et un temps de lecture', (locale) => {
    for (const slug of USER_DOC_PAGES) {
      const doc = userDoc(locale, slug)!
      expect(userDocSections(doc).sections.length, slug).toBeGreaterThan(0)
      expect(readMinutes(doc)).toBeGreaterThanOrEqual(1)
    }
  })

  it('recherche : page, section avec ancre, accents ignorés, rien pour une requête vide ou inconnue', () => {
    expect(searchUserDocs('fr', 'DEPANNAGE')).toContainEqual(expect.objectContaining({ slug: 'troubleshooting', anchor: null }))
    const antivirus = searchUserDocs('fr', 'antivirus')
    expect(antivirus).toContainEqual(expect.objectContaining({ slug: 'troubleshooting', anchor: 'l-antivirus-ou-windows-bloque-l-agent' }))
    expect(searchUserDocs('en', 'antivirus').every((h) => h.page === userDoc('en', h.slug)!.title)).toBe(true)
    expect(searchUserDocs('fr', '   ')).toEqual([])
    expect(searchUserDocs('fr', 'zzzz-introuvable')).toEqual([])
  })
})

describe('UserDocSections', () => {
  beforeEach(() => {
    missingKeys.length = 0
    document.body.innerHTML = ''
  })
  afterEach(() => {
    expect(missingKeys).toEqual([])
  })

  const sectionsOf = (source: string) => userDocSections(parseUserDoc(source).doc).sections

  it('étapes : vrai titre avec ancre, numéro dans la pastille, point pour une section sans numéro', () => {
    const w = mountWith(UserDocSections, fakeApi([]), { sections: sectionsOf('# T\n\n## Prérequis\n\nA.\n\n## Étape 1 : installer\n\n```powershell\nGet-Service x\n```\n'), layout: 'steps' })
    expect(w.find('h2#etape-1-installer').text()).toBe('Installer')
    expect(w.findAll('[data-test="doc-step-marker"]').map((m) => m.text())).toEqual(['', '1'])
    expect(w.find('[data-test="doc-code"]').text()).toContain('PowerShell')
  })

  it('repliable : fermé par défaut, ouvert par l’ancre de l’adresse puis au clic', async () => {
    const sections = sectionsOf('# T\n\n## Premier\n\nA.\n\n## Second\n\nB.\n')
    const w = mountWith(UserDocSections, fakeApi([]), { sections, layout: 'faq', openId: 'second' })
    const bodies = () => w.findAll('[data-test="doc-faq-body"]').map((b) => b.isVisible())
    const toggles = w.findAll('[data-test="doc-faq-toggle"]')
    expect(w.find('h2#second').exists()).toBe(true)
    expect(bodies()).toEqual([false, true])
    expect(toggles[1]!.attributes('aria-expanded')).toBe('true')
    await toggles[0]!.trigger('click')
    expect(bodies()).toEqual([true, true])
    await toggles[1]!.trigger('click')
    expect(bodies()).toEqual([true, false])
    await w.setProps({ openId: 'second' })
    await w.setProps({ openId: 'premier' })
    expect(bodies()).toEqual([true, false])
  })
})
