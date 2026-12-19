// Page publique de téléchargement de l'agent Android (ADR 0027) : la page `/d/<identifiant>` (APK, étapes
// d'installation hors store, mot de passe, refus) et sa carte de réglage dans Paramètres › Politiques
// (owner/admin seulement : activer, copier le lien, régénérer, définir ou retirer le mot de passe).
import { useRuntimeConfig } from '#imports'
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import DownloadPageCard from '~/components/DownloadPageCard.vue'
import PublicDownloadPage from '~/pages/d/[slug].vue'
import type { DownloadGrant, PublicPage } from '~/utils/download-page'

import { createFakeClient, mount, ok, resetApp, waitFor } from './helpers'

// Configuration publique du source (AGPL-3.0, #257) : posée par le test, jamais par défaut.
const SOURCE = { repository: 'https://git.example.test/org/rmm', commit: 'a'.repeat(40), ref: 'refs/tags/v0.5.0' }

const SLUG = 'AbCdEfGhIjKlMnOpQrStUvWxYz012-_9'
const APK = { version: '0.5.0', file_name: 'rmm-agent-0.5.0.apk', size_bytes: 2_400_000, sha256: 'ab'.repeat(32) }
const DOWNLOAD_URL = 'https://console.test/api/v1/agent-downloads/rmm_apk_x'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    client: null as unknown,
    capabilities: ref<string[]>([]),
    page: null as unknown as (slug: string) => Promise<PublicPage>,
    link: null as unknown as (slug: string, password?: string) => Promise<DownloadGrant>,
    opened: [] as string[],
  }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: { value: { client_ip: '203.0.113.7' } }, status: { value: 'success' }, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('usePublicDownload', () => () => ({
  client: { page: (slug: string) => h.page(slug), link: (slug: string, password?: string) => h.link(slug, password) },
  open: (url: string) => h.opened.push(url),
}))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: null }) } }))

beforeEach(async () => {
  await resetApp()
  Object.assign(useRuntimeConfig().public.source as object, SOURCE)
  h.opened.length = 0
})
afterEach(async () => {
  await resetApp()
})

describe('page publique /d/<identifiant>', () => {
  it('sans mot de passe : version, taille, SHA-256, étapes hors store, puis téléchargement', async () => {
    h.page = async () => ({ kind: 'ok', passwordRequired: false, apk: APK })
    const link = vi.fn(async () => ({ kind: 'ok', apk: APK, url: DOWNLOAD_URL }) as DownloadGrant)
    h.link = link
    const w = await mount(PublicDownloadPage, { route: `/d/${SLUG}` })
    await waitFor(() => w.find('[data-test="download-apk"]').exists())
    expect(w.get('[data-test="download-version"]').text()).toBe('0.5.0')
    expect(w.get('[data-test="download-sha256"]').text()).toBe('ab'.repeat(32))
    expect(w.find('[data-test="download-password"]').exists()).toBe(false)
    // Code source correspondant (AGPL-3.0, #257) : lien vers le tag de la configuration (jamais celui de l'APK)
    expect(w.get('[data-test="source-code-tree"]').attributes('href')).toBe('https://git.example.test/org/rmm/tree/v0.5.0')
    expect(w.get('[data-test="source-code-commit"]').attributes('title')).toBe('a'.repeat(40))
    expect(w.get('[data-test="source-code-tree"]').text()).toBe('Code source (AGPL-3.0)')
    expect(w.get('[data-test="source-code-archive"]').attributes('href')).toMatch(/\/archive\/refs\/tags\/v0\.5\.0\.tar\.gz$/)
    expect(w.get('[data-test="source-code-build"]').attributes('href')).toMatch(/\/blob\/v0\.5\.0\/docs\/exploitation\/agent-android\.md$/)
    const steps = w.get('[data-test="download-steps"]').text()
    expect(steps).toContain('Autoriser depuis cette source')
    expect(steps).toContain('Play Protect')
    expect(steps).toContain('Autoriser les paramètres restreints')
    await w.get('form').trigger('submit')
    await waitFor(() => h.opened.length === 1)
    expect(link).toHaveBeenCalledWith(SLUG, undefined)
    expect(h.opened).toEqual([DOWNLOAD_URL])
    expect(w.get('[data-test="download-again"]').attributes('href')).toBe(DOWNLOAD_URL)
  })

  it('protégée : rien de l’APK avant le mot de passe ; faux, puis essais épuisés, puis bon', async () => {
    h.page = async () => ({ kind: 'ok', passwordRequired: true, apk: null })
    const answers: DownloadGrant[] = [{ kind: 'invalid_password' }, { kind: 'locked', retryAfterSecs: 420 }, { kind: 'ok', apk: APK, url: DOWNLOAD_URL }]
    const link = vi.fn(async () => answers.shift() as DownloadGrant)
    h.link = link
    const w = await mount(PublicDownloadPage, { route: `/d/${SLUG}` })
    await waitFor(() => w.find('[data-test="download-password"]').exists())
    expect(w.find('[data-test="download-apk"]').exists()).toBe(false)
    await w.get('[data-test="download-password"]').setValue('mauvais mot de passe')
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('Mot de passe incorrect.'))
    expect(link).toHaveBeenLastCalledWith(SLUG, 'mauvais mot de passe')
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('réessayez dans 7 min'))
    await w.get('[data-test="download-password"]').setValue('bon mot de passe')
    await w.get('form').trigger('submit')
    await waitFor(() => h.opened.length === 1)
    expect(w.get('[data-test="download-version"]').text()).toBe('0.5.0')
    expect((w.get('[data-test="download-password"]').element as HTMLInputElement).value).toBe('')
  })

  it('page inconnue ou désactivée : message neutre ; aucun APK publié : dit clairement', async () => {
    h.page = async () => ({ kind: 'not_found' })
    const missing = await mount(PublicDownloadPage, { route: `/d/${SLUG}` })
    await waitFor(() => missing.find('[data-test="download-not-found"]').exists())
    await resetApp()
    h.page = async () => ({ kind: 'ok', passwordRequired: false, apk: null })
    const empty = await mount(PublicDownloadPage, { route: `/d/${SLUG}` })
    await waitFor(() => empty.find('[data-test="download-no-apk"]').exists())
    expect(empty.find('[data-test="download-submit"]').exists()).toBe(false)
  })
})

describe('carte « Page de téléchargement » (Politiques)', () => {
  function api(initial: { enabled: boolean; path: string | null; password_set: boolean }, android = true) {
    let page = { ...initial }
    return createFakeClient({
      'GET /download-page': () => ok(page),
      'PUT /download-page': (opts) => {
        const body = opts.body as { enabled: boolean; password?: string; remove_password?: boolean }
        page = {
          enabled: body.enabled,
          path: page.path ?? `/d/${SLUG}`,
          password_set: body.password ? true : body.remove_password ? false : page.password_set,
        }
        return ok(page)
      },
      'POST /download-page/regenerate': () => {
        page = { ...page, path: '/d/NouvelIdentifiantNouvelIdentifi' }
        return ok(page)
      },
      'GET /agent-releases': () => ok({ items: android ? [{ id: 'r1', version: '0.5.0', os_family: 'android', kind: 'binary', retired_at: null }] : [] }),
    })
  }

  it('technicien ou lecteur : carte absente, aucun appel', async () => {
    h.capabilities.value = ['view_machines', 'manage_enrollment']
    const fake = api({ enabled: true, path: `/d/${SLUG}`, password_set: false })
    h.client = fake.client
    const w = await mount(DownloadPageCard)
    expect(w.find('[data-test="download-page-card"]').exists()).toBe(false)
    expect(fake.calls).toEqual([])
  })

  it('owner/admin : activer affiche le lien et son QR code ; aucun APK publié : averti', async () => {
    h.capabilities.value = ['manage_download_page']
    const fake = api({ enabled: false, path: null, password_set: false }, false)
    h.client = fake.client
    const w = await mount(DownloadPageCard)
    await waitFor(() => w.find('[data-test="download-page-switch"]').exists())
    expect(w.find('[data-test="download-page-url"]').exists()).toBe(false)
    await w.get('[data-test="download-page-switch"]').trigger('click')
    await waitFor(() => w.find('[data-test="download-page-url"]').exists())
    expect(fake.callsTo('PUT', '/download-page')[0]?.options.body).toEqual({ enabled: true })
    expect(w.get('[data-test="download-page-url"]').text()).toMatch(new RegExp(`/d/${SLUG}$`))
    expect(w.get('[data-test="download-page-qr"]').html()).toContain('<svg')
    expect(w.find('[data-test="download-page-no-apk"]').exists()).toBe(true)
  })

  it('mot de passe : défini puis retiré, jamais relu ni conservé dans le champ', async () => {
    h.capabilities.value = ['manage_download_page']
    const fake = api({ enabled: true, path: `/d/${SLUG}`, password_set: false })
    h.client = fake.client
    const w = await mount(DownloadPageCard)
    await waitFor(() => w.find('[data-test="download-page-password"]').exists())
    await w.get('[data-test="download-page-password"]').setValue('court')
    expect(w.get('[data-test="download-page-password-set"]').attributes('disabled')).toBeDefined()
    await w.get('[data-test="download-page-password"]').setValue('Téléphones du parc')
    await w.get('form').trigger('submit')
    await waitFor(() => fake.callsTo('PUT', '/download-page').length === 1)
    expect(fake.callsTo('PUT', '/download-page')[0]?.options.body).toEqual({ enabled: true, password: 'Téléphones du parc' })
    expect((w.get('[data-test="download-page-password"]').element as HTMLInputElement).value).toBe('')
    await waitFor(() => w.find('[data-test="download-page-password-remove"]').exists())
    expect(w.html()).not.toContain('Téléphones du parc')
    await w.get('[data-test="download-page-password-remove"]').trigger('click')
    await waitFor(() => fake.callsTo('PUT', '/download-page').length === 2)
    expect(fake.callsTo('PUT', '/download-page')[1]?.options.body).toEqual({ enabled: true, remove_password: true })
  })

  it('régénérer demande une confirmation, puis remplace le lien', async () => {
    h.capabilities.value = ['manage_download_page']
    const fake = api({ enabled: true, path: `/d/${SLUG}`, password_set: false })
    h.client = fake.client
    const w = await mount(DownloadPageCard)
    await waitFor(() => w.find('[data-test="download-page-regenerate"]').exists())
    await w.get('[data-test="download-page-regenerate"]').trigger('click')
    expect(fake.callsTo('POST', '/download-page/regenerate')).toEqual([])
    expect(w.text()).toContain('L’ancien lien cessera aussitôt de fonctionner')
    await w.get('[data-test="download-page-regenerate"]').trigger('click')
    await waitFor(() => w.get('[data-test="download-page-url"]').text().endsWith('/d/NouvelIdentifiantNouvelIdentifi'))
    expect(fake.callsTo('POST', '/download-page/regenerate').length).toBe(1)
  })
})
