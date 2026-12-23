// Dépôt de paquets (lots 5 et 9) : création en assistant (étapes paquet, type, paramètres, fichier) de
// chaque type (MSI, EXE silencieux, winget, .deb, .rpm), correction d'une version et du paquet, dépôt du fichier
// avec progression puis taille et SHA-256 rendues par le serveur, refus 413 et 409 traduits, retrait
// (critère 6 : l'historique est gardé ; 409 si un déploiement actif s'en sert), fenêtres de
// maintenance avec fuseau horaire explicite, actions masquées sans `manage_packages`.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { useRouter } from '#imports'
import MaintenancePage from '~/pages/maintenance-windows/index.vue'
import PackagePage from '~/pages/packages/[id].vue'
import PackagesPage from '~/pages/packages/index.vue'
import NewPackagePage from '~/pages/packages/new.vue'
import type { UploadProgress, UploadResult } from '~/utils/package-upload'

import { createFakeClient, fail, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    client: null as unknown,
    uploader: null as unknown,
    capabilities: ref<string[]>([]),
    meStatus: ref('success'),
    org: ref<string | null>('org00000000000000000000000000001'),
  }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('usePackageUploader', () => () => h.uploader)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const PKG = '5a5a5a5a-0000-4000-8000-000000000001'
const V_MSI = '5a5a5a5a-0000-4000-8000-0000000000a1'
const V_READY = '5a5a5a5a-0000-4000-8000-0000000000a2'
const SHA = 'ab'.repeat(32)

const pkg = (extra: Record<string, unknown> = {}) => ({ id: PKG, name: '7-Zip', description: 'Archiveur', created_at: '2026-11-20T10:00:00Z', created_by: 'u1', retired_at: null, ...extra })
function version(id: string, kind: string, extra: Record<string, unknown> = {}) {
  return { id, package_id: PKG, kind, version: '24.08', install_args: [], success_exit_codes: [0, 3010], timeout_secs: 3600, ready: false, created_at: '2026-11-20T10:00:00Z', created_by: 'u1', retired_at: null, sha256: null, size_bytes: null, file_name: null, winget_id: null, winget_version: null, winget_source: null, ...extra }
}

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((r) => (resolve = r))
  return { promise, resolve }
}

/** Boîte de dialogue ouverte (téléportée dans le document), retrouvée par un élément qu'elle contient. */
function dialogOf(selector: string): HTMLElement {
  const el = document.body.querySelector(selector)
  const dialog = el?.closest<HTMLElement>('[role="dialog"]')
  if (!dialog) throw new Error(`boîte de dialogue introuvable autour de ${selector}`)
  return dialog
}
function buttonIn(root: ParentNode, text: string): HTMLButtonElement {
  const b = [...root.querySelectorAll<HTMLButtonElement>('button')].find((x) => x.textContent?.trim() === text)
  if (!b) throw new Error(`bouton « ${text} » introuvable`)
  return b
}
function setBodyValue(selector: string, value: string, event = 'input') {
  const el = document.body.querySelector<HTMLInputElement | HTMLSelectElement>(selector)
  if (!el) throw new Error(`champ ${selector} introuvable`)
  el.value = value
  el.dispatchEvent(new Event(event))
}
async function pickFile(w: Awaited<ReturnType<typeof mount>>, file: File) {
  const input = w.get('[data-test="file-input"]')
  Object.defineProperty(input.element, 'files', { value: [file], configurable: true })
  await input.trigger('change')
}

/** Assistant de création : nom (étape 1), type (étape 2), jusqu'aux paramètres (étape 3). */
async function toSettings(w: Awaited<ReturnType<typeof mount>>, name: string, kind = 'msi') {
  await w.get('[data-test="name"]').setValue(name)
  await w.get('form').trigger('submit')
  await waitFor(() => w.find(`[data-kind="${kind}"]`).exists())
  await w.get(`[data-kind="${kind}"]`).trigger('click')
  await w.get('form').trigger('submit')
  await waitFor(() => w.find('[data-test="version"]').exists())
}

function creationApi() {
  return createFakeClient({
    'POST /packages': (opts) => ok(pkg({ name: (opts.body as { name: string }).name }), 201),
    'POST /packages/{id}/versions': (opts) => ok(version(V_MSI, (opts.body as { kind: string }).kind, opts.body as Record<string, unknown>), 201),
  })
}

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'manage_packages']
  h.uploader = null
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Création d’un paquet', () => {
  it('MSI : paquet puis version créés, fichier déposé avec progression, taille et SHA-256 du serveur affichées', async () => {
    const fake = creationApi()
    h.client = fake.client
    const pending = deferred<UploadResult>()
    const calls: { id: string; name: string }[] = []
    h.uploader = (id: string, file: File, onProgress: (p: UploadProgress) => void) => {
      calls.push({ id, name: file.name })
      onProgress({ loaded: 500, total: 1000 })
      return pending.promise
    }
    const w = await mount(NewPackagePage, { route: '/packages/new' })
    await toSettings(w, '7-Zip')
    await w.get('[data-test="version"]').setValue('24.08')
    await w.get('[data-test="args"]').setValue('ALLUSERS=1')
    await w.get('form').trigger('submit')
    await waitFor(() => w.find('[data-test="upload-step"]').exists())
    expect(w.get('[data-step="3"]').attributes('data-state')).toBe('current')
    expect(w.get('[data-step="0"]').attributes('disabled')).toBeDefined()
    expect(fake.callsTo('POST', '/packages')[0]?.options.body).toEqual({ name: '7-Zip', description: '' })
    expect(fake.callsTo('POST', '/packages/{id}/versions')[0]?.options).toMatchObject({ params: { path: { id: PKG } }, body: { kind: 'msi', version: '24.08', install_args: ['ALLUSERS=1'] } })

    await pickFile(w, new File([new Uint8Array(1000)], '7z2408-x64.msi'))
    expect(w.get('[data-test="file-name"]').text()).toBe('7z2408-x64.msi')
    await w.get('[data-test="upload"]').trigger('click')
    await waitFor(() => w.find('[data-test="upload-progress"]').exists())
    expect(w.get('[data-test="upload-percent"]').text()).toContain('50')
    expect(calls).toEqual([{ id: V_MSI, name: '7z2408-x64.msi' }])

    pending.resolve({ ok: true, version: version(V_MSI, 'msi', { ready: true, sha256: SHA, size_bytes: 1000, file_name: '7z2408-x64.msi' }) as never })
    await waitFor(() => w.find('[data-test="upload-done"]').exists())
    expect(w.get('[data-test="upload-sha"]').text()).toBe(SHA)
    expect(w.get('[data-test="upload-size"]').text()).not.toBe('')
  })

  it.each([
    [413, 'too_large', 'Fichier trop volumineux'],
    [409, 'quota_exceeded', 'Quota du dépôt'],
    [409, 'conflict', 'déjà son fichier'],
  ])('refus %i %s traduit', async (status, code, text) => {
    h.client = creationApi().client
    h.uploader = async () => ({ ok: false, status, code })
    const w = await mount(NewPackagePage, { route: '/packages/new' })
    await toSettings(w, '7-Zip')
    await w.get('[data-test="version"]').setValue('24.08')
    await w.get('form').trigger('submit')
    await waitFor(() => w.find('[data-test="file-input"]').exists())
    await pickFile(w, new File([new Uint8Array(10)], 'gros.msi'))
    await w.get('[data-test="upload"]').trigger('click')
    await waitFor(() => w.find('[role="alert"]').exists())
    expect(w.get('[role="alert"]').text()).toContain(text)
    expect(w.find('[data-test="upload-done"]').exists()).toBe(false)
  })

  it('EXE silencieux : sans arguments la création est bloquée, puis envoyée avec /S', async () => {
    const fake = creationApi()
    h.client = fake.client
    const w = await mount(NewPackagePage, { route: '/packages/new' })
    await toSettings(w, 'Notepad++', 'exe')
    await w.get('[data-test="version"]').setValue('8.7')
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('Un EXE doit recevoir ses arguments silencieux.'))
    expect(fake.callsTo('POST', '/packages')).toHaveLength(0)

    // Nom de l'installeur en argument : avertissement, sans bloquer (#339).
    await w.get('[data-test="args"]').setValue('npp.exe\n/S')
    await waitFor(() => w.find('[data-test="args-file-name"]').exists())
    expect(w.get('[data-test="args-file-name"]').text()).toContain('nom de l’installeur')
    await w.get('[data-test="args"]').setValue('/S')
    await waitFor(() => !w.find('[data-test="args-file-name"]').exists())
    await w.get('form').trigger('submit')
    await waitFor(() => fake.callsTo('POST', '/packages/{id}/versions').length === 1)
    expect(fake.callsTo('POST', '/packages/{id}/versions')[0]?.options.body).toMatchObject({ kind: 'exe', version: '8.7', install_args: ['/S'] })
  })

  it('winget : identifiant exact envoyé, aucun fichier à déposer, ouverture du paquet', async () => {
    const fake = creationApi()
    h.client = fake.client
    const w = await mount(NewPackagePage, { route: '/packages/new' })
    await toSettings(w, '7-Zip', 'winget')
    expect(w.find('[data-test="args"]').exists()).toBe(false)
    expect(w.findAll('[data-test="stepper"] li')).toHaveLength(3)
    await w.get('[data-test="version"]').setValue('24.08')
    await w.get('[data-test="winget-id"]').setValue('7zip.7zip')
    await w.get('[data-test="winget-source"]').setValue('msstore')
    await w.get('form').trigger('submit')
    await waitFor(() => fake.callsTo('POST', '/packages/{id}/versions').length === 1)
    const body = fake.callsTo('POST', '/packages/{id}/versions')[0]?.options.body as Record<string, unknown>
    expect(body).toMatchObject({ kind: 'winget', version: '24.08', winget_id: '7zip.7zip', winget_source: 'msstore' })
    expect(body.install_args).toBeUndefined()
    const router = useRouter()
    await waitFor(() => router.currentRoute.value.path === `/packages/${PKG}`)
    expect(w.find('[data-test="upload-step"]').exists()).toBe(false)
  })

  it('winget : identifiant du Microsoft Store refusé sans source, envoyé avec la source msstore', async () => {
    const fake = creationApi()
    h.client = fake.client
    const w = await mount(NewPackagePage, { route: '/packages/new' })
    await toSettings(w, 'WhatsApp', 'winget')
    await w.get('[data-test="version"]').setValue('2.24')
    await w.get('[data-test="winget-id"]').setValue('9NBLGGH4NNS1')
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('Identifiant winget exact attendu'))
    expect(fake.callsTo('POST', '/packages')).toHaveLength(0)

    await w.get('[data-test="winget-source"]').setValue('msstore')
    await w.get('form').trigger('submit')
    await waitFor(() => fake.callsTo('POST', '/packages/{id}/versions').length === 1)
    const body = fake.callsTo('POST', '/packages/{id}/versions')[0]?.options.body as Record<string, unknown>
    expect(body).toMatchObject({ kind: 'winget', version: '2.24', winget_id: '9NBLGGH4NNS1', winget_source: 'msstore' })
  })

  it.each([
    ['deb', '.deb', 'apt-get install -y', 'agent_2.1-1_amd64.deb'],
    ['rpm', '.rpm', 'dnf install -y', 'agent-2.1-1.x86_64.rpm'],
  ])('%s (lot 9) : options facultatives, fichier %s déposé, empreinte du serveur affichée', async (kind, ext, help, fileName) => {
    const fake = creationApi()
    h.client = fake.client
    const calls: string[] = []
    h.uploader = async (_id: string, file: File) => {
      calls.push(file.name)
      return { ok: true, version: version(V_MSI, kind, { ready: true, sha256: SHA, size_bytes: 2000, file_name: file.name }) as never }
    }
    const w = await mount(NewPackagePage, { route: '/packages/new' })
    await w.get('[data-test="name"]').setValue('Agent de sauvegarde')
    await w.get('form').trigger('submit')
    await waitFor(() => w.find(`[data-kind="${kind}"]`).exists())
    await w.get(`[data-kind="${kind}"]`).trigger('click')
    expect(w.get(`[data-kind="${kind}"]`).attributes('aria-checked')).toBe('true')
    await w.get('form').trigger('submit')
    await waitFor(() => w.find('[data-test="version"]').exists())
    expect(w.get('[data-test="args-help"]').text()).toContain(help)
    await w.get('[data-test="version"]').setValue('2.1-1')
    await w.get('form').trigger('submit')
    await waitFor(() => w.find('[data-test="file-input"]').exists())
    const body = fake.callsTo('POST', '/packages/{id}/versions')[0]?.options.body as Record<string, unknown>
    expect(body).toMatchObject({ kind, version: '2.1-1', install_args: [] })
    expect(body.winget_id).toBeUndefined()
    expect(w.get('[data-test="file-input"]').attributes('accept')).toBe(ext)
    await pickFile(w, new File([new Uint8Array(2000)], fileName))
    await w.get('[data-test="upload"]').trigger('click')
    await waitFor(() => w.find('[data-test="upload-done"]').exists())
    expect(calls).toEqual([fileName])
    expect(w.get('[data-test="upload-sha"]').text()).toBe(SHA)
  })

  it('assistant : nom exigé avant de passer, retour en arrière sans perdre la saisie', async () => {
    const fake = creationApi()
    h.client = fake.client
    const w = await mount(NewPackagePage, { route: '/packages/new' })
    expect(w.get('[data-step="0"]').attributes('data-state')).toBe('current')
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('Donnez un nom au paquet.'))
    expect(w.find('[data-kind="msi"]').exists()).toBe(false)

    await toSettings(w, 'Notepad++', 'exe')
    await w.get('[data-test="version"]').setValue('8.7')
    // Retour au type par le bouton, puis au paquet par l'étape 1 du fil.
    await w.get('[data-test="previous"]').trigger('click')
    await waitFor(() => w.find('[data-kind="exe"]').exists())
    expect(w.get('[data-kind="exe"]').attributes('aria-checked')).toBe('true')
    await w.get('[data-step="0"]').trigger('click')
    await waitFor(() => w.find('[data-test="name"]').exists())
    expect((w.get('[data-test="name"]').element as HTMLInputElement).value).toBe('Notepad++')
    // Les étapes franchies se rouvrent d'un clic : les paramètres saisis sont toujours là.
    await w.get('[data-step="2"]').trigger('click')
    await waitFor(() => w.find('[data-test="version"]').exists())
    expect((w.get('[data-test="version"]').element as HTMLInputElement).value).toBe('8.7')
    expect(fake.callsTo('POST', '/packages')).toHaveLength(0)
  })

  it('sans manage_packages : formulaire refusé, bouton « Nouveau paquet » masqué', async () => {
    h.capabilities.value = ['view_machines']
    h.client = createFakeClient({ 'GET /packages': () => ok({ items: [pkg()], next_offset: null }) }).client
    const w = await mount(NewPackagePage, { route: '/packages/new' })
    expect(w.find('[data-test="forbidden"]').exists()).toBe(true)
    expect(w.find('form').exists()).toBe(false)
    const list = await mount(PackagesPage, { route: '/packages' })
    await waitFor(() => list.findAll('[data-test="package-row"]').length === 1)
    expect(list.find('[data-test="new-package"]').exists()).toBe(false)
  })
})

describe('Détail d’un paquet', () => {
  function detailApi(retire: () => ReturnType<typeof ok>, extra: Parameters<typeof createFakeClient>[0] = {}) {
    return createFakeClient({
      'GET /packages/{id}': () => ok({ package: pkg(), versions: [version(V_READY, 'msi', { ready: true, sha256: SHA, size_bytes: 2048, file_name: '7z.msi' }), version(V_MSI, 'exe', { version: '24.09', created_at: '2026-11-21T10:00:00Z', install_args: ['/S'] })] }),
      'DELETE /packages/{id}': retire,
      'DELETE /package-versions/{id}': () => ok(undefined, 204),
      ...extra,
    })
  }

  it('versions : empreinte du serveur, version sans fichier à déposer, lien de déploiement', async () => {
    h.client = detailApi(() => ok(undefined, 204)).client
    const w = await mount(PackagePage, { route: `/packages/${PKG}` })
    await waitFor(() => w.find('[data-test="package-name"]').exists())
    expect(w.get(`[data-version="${V_READY}"] [data-test="version-sha"]`).text()).toBe(SHA)
    expect(w.get(`[data-version="${V_READY}"] [data-test="deploy-version"]`).attributes('href')).toBe(`/deployments/new?version=${V_READY}`)
    expect(w.find(`[data-version="${V_MSI}"] [data-test="awaiting-file"]`).exists()).toBe(true)
    expect(w.find(`[data-version="${V_MSI}"] [data-test="file-upload"]`).exists()).toBe(true)
  })

  it('retrait : l’interface dit que l’historique est gardé ; 409 traduit (déploiement actif)', async () => {
    const fake = detailApi(() => fail(409, 'conflict'))
    h.client = fake.client
    const w = await mount(PackagePage, { route: `/packages/${PKG}` })
    await waitFor(() => w.find('[data-test="retire-package"]').exists())
    await w.get('[data-test="retire-package"]').trigger('click')
    await waitFor(() => !!document.body.querySelector('[data-test="history-kept"]'))
    expect(document.body.querySelector('[data-test="history-kept"]')?.textContent).toContain('L’historique est conservé')
    buttonIn(dialogOf('[data-test="history-kept"]'), 'Retirer le paquet').click()
    await waitFor(() => fake.callsTo('DELETE', '/packages/{id}').length === 1)
    await waitFor(() => !!dialogOf('[data-test="history-kept"]').querySelector('[role="alert"]'))
    expect(dialogOf('[data-test="history-kept"]').querySelector('[role="alert"]')?.textContent).toContain('Un déploiement actif utilise ce paquet')
  })

  it('correction d’une version : saisie préremplie, type gardé, version mise à jour', async () => {
    const fake = detailApi(() => ok(undefined, 204), {
      'PUT /package-versions/{id}': (opts) => ok(version(V_MSI, 'exe', { ...(opts.body as object) })),
    })
    h.client = fake.client
    const w = await mount(PackagePage, { route: `/packages/${PKG}` })
    await waitFor(() => w.find(`[data-version="${V_MSI}"] [data-test="edit-version"]`).exists())
    await w.get(`[data-version="${V_MSI}"] [data-test="edit-version"]`).trigger('click')
    await waitFor(() => !!document.body.querySelector('[role="dialog"] [data-test="args"]'))
    const dialog = dialogOf('[data-test="args"]')
    expect(dialog.querySelector('[data-kind]')).toBeNull()
    expect((dialog.querySelector('[data-test="args"]') as HTMLTextAreaElement).value).toBe('/S')
    expect((dialog.querySelector('[data-test="version"]') as HTMLInputElement).value).toBe('24.09')
    setBodyValue('[role="dialog"] [data-test="args"]', '/S\n/D=C:\\Outils')
    buttonIn(dialog, 'Enregistrer').click()
    await waitFor(() => fake.callsTo('PUT', '/package-versions/{id}').length === 1)
    const call = fake.callsTo('PUT', '/package-versions/{id}')[0]?.options as { params: unknown; body: Record<string, unknown> }
    expect(call.params).toEqual({ path: { id: V_MSI } })
    expect(call.body).toMatchObject({ version: '24.09', install_args: ['/S', '/D=C:\\Outils'], success_exit_codes: [0, 3010], timeout_secs: 3600 })
    expect('kind' in call.body).toBe(false)
    await waitFor(() => w.get(`[data-version="${V_MSI}"]`).text().includes('/S /D=C:\\Outils'))
  })

  it('correction refusée (409, déploiement actif) : message traduit, boîte gardée ouverte', async () => {
    h.client = detailApi(() => ok(undefined, 204), { 'PUT /package-versions/{id}': () => fail(409, 'conflict') }).client
    const w = await mount(PackagePage, { route: `/packages/${PKG}` })
    await waitFor(() => w.find(`[data-version="${V_READY}"] [data-test="edit-version"]`).exists())
    await w.get(`[data-version="${V_READY}"] [data-test="edit-version"]`).trigger('click')
    await waitFor(() => !!document.body.querySelector('[role="dialog"] [data-test="version"]'))
    buttonIn(dialogOf('[data-test="version"]'), 'Enregistrer').click()
    await waitFor(() => !!dialogOf('[data-test="version"]').querySelector('[role="alert"]'))
    expect(dialogOf('[data-test="version"]').querySelector('[role="alert"]')?.textContent).toContain('avant de la modifier')
  })

  it('modification du paquet : nom et description envoyés, en-tête mis à jour', async () => {
    const fake = detailApi(() => ok(undefined, 204), {
      'PATCH /packages/{id}': (opts) => ok(pkg(opts.body as Record<string, unknown>)),
    })
    h.client = fake.client
    const w = await mount(PackagePage, { route: `/packages/${PKG}` })
    await waitFor(() => w.find('[data-test="edit-package"]').exists())
    await w.get('[data-test="edit-package"]').trigger('click')
    await waitFor(() => !!document.body.querySelector('[data-test="edit-package-name"]'))
    setBodyValue('[data-test="edit-package-name"]', ' 7-Zip x64 ')
    buttonIn(dialogOf('[data-test="edit-package-name"]'), 'Enregistrer').click()
    await waitFor(() => fake.callsTo('PATCH', '/packages/{id}').length === 1)
    expect(fake.callsTo('PATCH', '/packages/{id}')[0]?.options.body).toEqual({ name: '7-Zip x64', description: 'Archiveur' })
    await waitFor(() => w.get('[data-test="package-name"]').text() === '7-Zip x64')
  })

  it('sans manage_packages : ni ajout, ni retrait, ni dépôt', async () => {
    h.capabilities.value = ['view_machines']
    h.client = detailApi(() => ok(undefined, 204)).client
    const w = await mount(PackagePage, { route: `/packages/${PKG}` })
    await waitFor(() => w.find('[data-test="package-name"]').exists())
    for (const sel of ['add-version', 'edit-package', 'edit-version', 'retire-package', 'retire-version', 'file-upload', 'deploy-version']) {
      expect(w.find(`[data-test="${sel}"]`).exists()).toBe(false)
    }
  })
})

describe('Fenêtres de maintenance', () => {
  const NY = { id: 'w1', name: 'Nuits', days: ['monday', 'friday'], start_time: '22:00', duration_minutes: 120, timezone: 'America/New_York', next_opening_at: '2026-11-28T03:00:00Z', created_at: '2026-11-01T10:00:00Z', created_by: 'u1' }

  it('liste : heures lues dans le fuseau de la fenêtre, passage de minuit signalé', async () => {
    h.client = createFakeClient({ 'GET /maintenance-windows': () => ok({ items: [NY], next_offset: null }) }).client
    const w = await mount(MaintenancePage, { route: '/maintenance-windows' })
    await waitFor(() => w.findAll('[data-test="window-row"]').length === 1)
    expect(w.get('[data-test="window-hours"]').text()).toBe('22:00 – 00:00 (lendemain)')
    expect(w.get('[data-test="window-timezone"]').text()).toBe('America/New_York')
  })

  it('création : fuseau horaire choisi explicitement et envoyé', async () => {
    const fake = createFakeClient({
      'GET /maintenance-windows': () => ok({ items: [], next_offset: null }),
      'POST /maintenance-windows': (opts) => ok({ ...NY, ...(opts.body as object), id: 'w2' }, 201),
    })
    h.client = fake.client
    const w = await mount(MaintenancePage, { route: '/maintenance-windows' })
    await waitFor(() => w.find('[data-test="empty"]').exists())
    await w.get('[data-test="new-window"]').trigger('click')
    await waitFor(() => !!document.body.querySelector('[data-test="window-timezone"]'))
    setBodyValue('[data-test="window-name"]', 'Nuits de Tokyo')
    setBodyValue('[data-test="window-timezone"]', 'Asia/Tokyo', 'change')
    await waitFor(() => document.body.querySelector('[data-test="window-summary"]')?.textContent?.includes('Asia/Tokyo') ?? false)
    expect(document.body.querySelector('[data-test="window-summary"]')?.textContent).toContain('le lendemain')
    buttonIn(dialogOf('[data-test="window-timezone"]'), 'Créer la fenêtre').click()
    await waitFor(() => fake.callsTo('POST', '/maintenance-windows').length === 1)
    expect(fake.callsTo('POST', '/maintenance-windows')[0]?.options.body).toEqual({
      name: 'Nuits de Tokyo',
      days: ['monday', 'tuesday', 'wednesday', 'thursday', 'friday'],
      start_time: '22:00',
      duration_minutes: 120,
      timezone: 'Asia/Tokyo',
    })
  })

  it('sans manage_packages : ni création, ni modification, ni suppression', async () => {
    h.capabilities.value = ['view_machines']
    h.client = createFakeClient({ 'GET /maintenance-windows': () => ok({ items: [NY], next_offset: null }) }).client
    const w = await mount(MaintenancePage, { route: '/maintenance-windows' })
    await waitFor(() => w.findAll('[data-test="window-row"]').length === 1)
    for (const sel of ['new-window', 'edit-window', 'delete-window']) expect(w.find(`[data-test="${sel}"]`).exists()).toBe(false)
  })
})
