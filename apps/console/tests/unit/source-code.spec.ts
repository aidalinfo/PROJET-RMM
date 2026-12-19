// Code source correspondant (AGPL-3.0 § 6(d) et § 13, issue #257) : liens dérivés de la SEULE configuration
// (dépôt, commit, ref), aucun dépôt par défaut, aucune adresse écrite dans app/ ou server/, chaînes FR/EN présentes.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'

import { describe, expect, it } from 'vitest'

import { buildSourceLinks, sourceCommit, sourceRepository, sourceTag } from '../../app/utils/source-code'

const root = new URL('../../', import.meta.url).pathname
const REPO = 'https://git.example.test/org/rmm'
const SHA = '0123456789abcdef0123456789abcdef01234567'

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return files(p)
    return /\.(ts|vue)$/.test(p) ? [p] : []
  })
}

describe('code source correspondant : les cinq cas', () => {
  it('(a) dépôt valide + ref de release : liens au tag, commit exact affiché si présent', () => {
    const links = buildSourceLinks({ repository: `${REPO}.git/`, commit: SHA.toUpperCase(), ref: 'refs/tags/v0.17.8' }, 'linux')
    expect(links).toEqual({
      state: 'tag',
      repository: REPO,
      tag: 'v0.17.8',
      commit: SHA,
      tree: `${REPO}/tree/v0.17.8`,
      archive: `${REPO}/archive/refs/tags/v0.17.8.tar.gz`,
      build: `${REPO}/blob/v0.17.8/docs/exploitation/agent-linux.md`,
      buildDir: `${REPO}/tree/v0.17.8/build/agent-linux`,
    })
    // sans commit : le tag suffit
    expect(buildSourceLinks({ repository: REPO, ref: 'refs/tags/v1.2.3' })).toMatchObject({ state: 'tag', commit: null, tree: `${REPO}/tree/v1.2.3` })
  })

  it('(b) dépôt valide, pas de tag mais un commit : liens sur le commit', () => {
    for (const ref of ['refs/heads/feature/x', 'refs/pull/12/merge', '', undefined]) {
      expect(buildSourceLinks({ repository: REPO, commit: SHA, ref })).toEqual({
        state: 'commit',
        repository: REPO,
        tag: null,
        commit: SHA,
        tree: `${REPO}/tree/${SHA}`,
        archive: `${REPO}/archive/${SHA}.tar.gz`,
        build: `${REPO}/blob/${SHA}/docs/exploitation/binaires-agent.md`,
        buildDir: `${REPO}/tree/${SHA}/build/agent-windows`,
      })
    }
  })

  it('(c) dépôt valide sans tag ni commit : « version non identifiée », aucun lien inventé', () => {
    for (const config of [{ repository: REPO }, { repository: REPO, commit: 'pas-un-sha', ref: 'refs/heads/main' }]) {
      expect(buildSourceLinks(config)).toEqual({ state: 'unidentified', repository: REPO, tag: null, commit: null, tree: null, archive: null, build: null, buildDir: null })
    }
  })

  it('(d) dépôt absent ou invalide : aucun lien, le commit exact s’il existe, sinon « non configuré »', () => {
    const invalid = ['', '  ', undefined, 'http://insecure.test/x', 'javascript:alert(1)', 'https://u:p@example.test/x', 'pas une url', 'https://example.test/x?a=1', 'https://example.test/x#f', 'git@example.test:o/r.git']
    for (const repository of invalid) {
      const withCommit = buildSourceLinks({ repository, commit: SHA, ref: 'refs/tags/v0.17.8' })
      expect(withCommit).toEqual({ state: 'commit-only', repository: null, tag: null, commit: SHA, tree: null, archive: null, build: null, buildDir: null })
      const without = buildSourceLinks({ repository, ref: 'refs/tags/v0.17.8' })
      expect(without).toEqual({ state: 'unconfigured', repository: null, tag: null, commit: null, tree: null, archive: null, build: null, buildDir: null })
    }
    // configuration entièrement absente : aucun repli vers un dépôt amont
    expect(buildSourceLinks(undefined)).toMatchObject({ state: 'unconfigured', tree: null, archive: null, build: null })
    expect(JSON.stringify(buildSourceLinks(undefined))).not.toContain('github.com')
  })
})

describe('validation de la configuration', () => {
  it('le tag n’existe que pour une ref exactement refs/tags/vX.Y.Z', () => {
    expect(sourceTag({ ref: 'refs/tags/v0.17.8' })).toBe('v0.17.8')
    for (const ref of ['v0.17.8', 'refs/tags/0.17.8', 'refs/tags/v0.17', 'refs/tags/v0.17.8-rc1', 'refs/tags/v0.17.8/x', 'refs/heads/v0.17.8', 'xrefs/tags/v1.2.3', '', undefined]) {
      expect(sourceTag({ ref })).toBeNull()
    }
  })

  it('le commit est un SHA de 40 hexadécimaux', () => {
    expect(sourceCommit({ commit: SHA })).toBe(SHA)
    for (const commit of ['', 'abc123', 'g'.repeat(40), `${SHA}0`, undefined]) expect(sourceCommit({ commit })).toBeNull()
  })

  it('le dépôt : https sans identifiants, requête ni fragment ; normalisé', () => {
    expect(sourceRepository({ repository: 'https://git.example.test/org/rmm.git/' })).toBe(REPO)
    expect(sourceRepository({ repository: 'https://git.example.test' })).toBe('https://git.example.test')
    expect(sourceRepository({ repository: 'http://git.example.test/org/rmm' })).toBeNull()
  })
})

describe('aucune adresse de dépôt en dur', () => {
  const sources = [...files(join(root, 'app')), ...files(join(root, 'server'))]

  it('ni module de configuration par défaut, ni constante de dépôt dans app/ et server/', () => {
    const offenders = sources
      .filter((f) => /DEFAULT_SOURCE_REPOSITORY/.test(readFileSync(f, 'utf8')))
      .map((f) => relative(root, f))
    expect(offenders).toEqual([])
  })

  it('aucune adresse d’hébergeur de code (github, gitlab, codeberg, bitbucket) dans app/ et server/', () => {
    const forge = /https?:\/\/(?:www\.)?(?:github\.com|gitlab\.com|codeberg\.org|bitbucket\.org)\//i
    const offenders = sources.filter((f) => forge.test(readFileSync(f, 'utf8'))).map((f) => relative(root, f))
    expect(offenders).toEqual([])
  })

  it('nuxt.config.ts ne fixe aucun dépôt : valeurs vides', () => {
    const config = readFileSync(join(root, 'nuxt.config.ts'), 'utf8')
    expect(config).toContain("source: { repository: '', commit: '', ref: '' }")
    expect(config).not.toMatch(/PROJET-RMM/)
  })
})

describe('chaînes', () => {
  it('les deux langues portent les mêmes clés', () => {
    const keys = ['archive', 'build', 'commit', 'label', 'link', 'notConfigured', 'unidentified', 'version']
    for (const lang of ['fr', 'en']) {
      const json = JSON.parse(readFileSync(join(root, `i18n/locales/${lang}.json`), 'utf8')) as { sourceCode: Record<string, string> }
      expect(Object.keys(json.sourceCode).sort()).toEqual(keys)
      expect(json.sourceCode.link).toContain('AGPL-3.0')
      expect(json.sourceCode.commit).toContain('{commit}')
    }
  })
})
