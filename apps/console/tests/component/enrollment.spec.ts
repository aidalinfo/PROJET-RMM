// « Ajouter un appareil » : le secret du jeton n'est montré qu'une fois, la commande d'installation ne
// le contient jamais (il passe par l'entrée standard), et il est oublié à la fermeture. Choix du système
// (ADR 0015) : dernière version publiée, empreinte affichée, téléchargement et commande propre au système.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, type Mock, vi } from 'vitest'

import { useNuxtApp } from '#imports'
import EnrollmentCreateModal from '~/components/EnrollmentCreateModal.vue'
import EnrollmentPage from '~/pages/devices/enrollment.vue'

import { createFakeClient, fail, type FakeResponse, GROUP_A, GROUPS, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    client: null as unknown,
    capabilities: ref<string[]>([]),
    meStatus: ref('success'),
    me: ref<{ instance_admin: boolean } | null>(null),
    org: ref<string | null>('org00000000000000000000000000001'),
    download: null as unknown as Mock,
  }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: h.me, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/composables/useReleaseDownloader', () => ({ useReleaseDownloader: () => h.download }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const SECRET = 'rmm_enr_S3cr3t-Value-0123456789abcdef'
const PIN = 'cd'.repeat(32)

function token(state = 'active') {
  return { id: '5d1c0000-0000-4000-8000-000000000001', group_id: GROUP_A, label: 'Agence Paris', created_by: 'u1', created_at: '2026-11-27T10:00:00Z', expires_at: '2026-11-28T10:00:00Z', max_uses: 5, use_count: 1, state, revoked_at: null }
}

const SHA = 'ef'.repeat(32)

function release(version: string, os_family: string, arch: string, kind: string, file_name: string) {
  return { id: `rel-${version}-${os_family}-${arch}-${kind}`, version, os_family, arch, kind, file_name, sha256: SHA, size_bytes: 4_200_000, notes: '', published_at: '2026-11-27T10:00:00Z', retired_at: null }
}

const RELEASES = [
  release('0.2.0', 'windows', 'x86_64', 'binary', 'rmm-agent.exe'),
  release('0.2.0', 'linux', 'x86_64', 'binary', 'rmm-agent'),
  release('0.1.0', 'linux', 'x86_64', 'deb', 'rmm-agent_0.1.0-1_amd64.deb'),
  release('0.2.0', 'linux', 'x86_64', 'deb', 'rmm-agent_0.2.0-1_amd64.deb'),
  release('0.2.0', 'macos', 'aarch64', 'binary', 'rmm-agent'),
]

function api(install: { agent_url: string | null; server_cert_fingerprint: string | null }, releases: unknown[] = []) {
  return createFakeClient({
    'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
    'GET /agent-releases': () => ok({ items: releases }),
    'POST /enrollment-tokens': () => ok({ token: token(), secret: SECRET, install }, 201),
    'GET /enrollment-tokens': () => ok({ items: [token(), token('revoked')], next_offset: null }),
    'POST /enrollment-tokens/{id}/revoke': () => ok(token('revoked')),
  })
}

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'manage_enrollment']
  h.me.value = { instance_admin: false }
  h.download = vi.fn(async () => ({ ok: true, blob: new Blob(['x']) }))
  await resetApp()
})
afterEach(async () => {
  vi.restoreAllMocks()
  await resetApp()
})

async function createToken(w: Awaited<ReturnType<typeof mount>>) {
  await w.setProps({ open: true })
  await waitFor(() => !!document.body.querySelector('[data-test="token-label"]'))
  const label = document.body.querySelector<HTMLInputElement>('[data-test="token-label"]')!
  label.value = 'Agence Paris'
  label.dispatchEvent(new Event('input'))
  await waitFor(() => !!document.body.querySelector<HTMLOptionElement>(`[data-test="token-group"] option[value="${GROUP_A}"]`))
  const group = document.body.querySelector<HTMLSelectElement>('[data-test="token-group"]')!
  group.value = GROUP_A
  group.dispatchEvent(new Event('change'))
  const primary = () => document.body.querySelector<HTMLButtonElement>('form + div button:last-child')
  await waitFor(() => !!primary() && !primary()!.disabled)
  primary()!.click()
  await waitFor(() => !!document.body.querySelector('[data-test="secret"]'))
}

describe('Ajouter un appareil', () => {
  it('montre le secret une fois, avec une commande qui ne le contient pas', async () => {
    const fake = api({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN })
    h.client = fake.client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)

    const body = fake.callsTo('POST', '/enrollment-tokens')[0]?.options.body
    expect(body).toEqual({ label: 'Agence Paris', group_id: GROUP_A, valid_for_secs: 86400, max_uses: 1 })
    expect(document.body.querySelector('[data-test="secret"]')?.textContent).toBe(SECRET)
    expect(document.body.querySelector('[data-test="secret-once"]')?.textContent).toContain('ne sera plus jamais affiché')
    const command = document.body.querySelector('[data-test="install-command"]')?.textContent ?? ''
    expect(command).toContain("--server-url 'wss://agents.exemple.fr/agent'")
    expect(command).toContain(`--pin '${PIN}'`)
    expect(command).toMatch(/\| \.\\rmm-agent\.exe install .* --enrollment-token-file -$/)
    expect(command).not.toContain(SECRET)

    // Fermeture : le secret disparaît du DOM et de l'état ; une réouverture repart d'un formulaire vierge.
    await w.setProps({ open: false })
    await waitFor(() => !document.body.innerHTML.includes(SECRET))
    await w.setProps({ open: true })
    await waitFor(() => !!document.body.querySelector('[data-test="token-label"]'))
    expect(document.body.innerHTML).not.toContain(SECRET)
    expect(JSON.stringify(useNuxtApp().payload.state)).not.toContain(SECRET)
  })

  it('sans URL du plan agent : avertissement au lieu d’une commande trompeuse', async () => {
    h.client = api({ agent_url: null, server_cert_fingerprint: null }).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    expect(document.body.querySelector('[data-test="install-command"]')).toBeNull()
    expect(document.body.querySelector('[data-test="install-missing"]')?.textContent).toContain('RMM_AGENT_PUBLIC_URL')
  })
})

describe('Ajouter un téléphone Android (lot 13)', () => {
  const APK = { ...release('0.4.0', 'android', 'aarch64', 'binary', 'rmm-agent.apk') }
  const LINK_PATH = '/api/v1/agent-downloads/rmm_apk_LienSansCompte0123456789abcdefghijklmnopq'

  function androidApi(install: { agent_url: string | null; server_cert_fingerprint: string | null }, releases: unknown[]) {
    const fake = api(install, releases)
    fake.routes['POST /agent-releases/{id}/download-links'] = () => ok({ id: 'l1', release_id: APK.id, path: LINK_PATH, expires_at: '2026-12-02T10:00:00Z', max_downloads: 10 }, 201)
    fake.routes['POST /agent-download-links/{id}/revoke'] = () => ok(undefined, 204)
    return fake
  }

  function clickTest(id: string) {
    document.body.querySelector<HTMLButtonElement>(`[data-test="${id}"]`)!.click()
  }

  it('QR code de téléchargement (lien sans compte de la dernière version) et QR code d’enrôlement', async () => {
    const fake = androidApi({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, [...RELEASES, APK, release('0.3.0', 'android', 'aarch64', 'binary', 'old.apk')])
    h.client = fake.client
    const w = await mount(EnrollmentCreateModal, { props: { open: false, android: true } })
    await createToken(w)
    // #59 : pas de lien tant que la personne ne le demande pas.
    await waitFor(() => !!document.body.querySelector('[data-test="android-create-link"]'))
    expect(fake.callsTo('POST', '/agent-releases/{id}/download-links')).toHaveLength(0)
    clickTest('android-create-link')
    await waitFor(() => !!document.body.querySelector('[data-test="android-download-url"]'))
    expect(text('android-link-limits')).toContain('10')
    // Lien créé pour la dernière version Android publiée.
    const link = fake.callsTo('POST', '/agent-releases/{id}/download-links')[0]
    expect((link?.options.params as { path: { id: string } }).path.id).toBe(APK.id)
    expect(text('android-download-url')).toBe(`${window.location.origin}${LINK_PATH}`)
    expect(text('android-apk')).toContain('rmm-agent.apk')
    expect(document.body.querySelector('[data-test="android-download-qr"] svg')).not.toBeNull()
    expect(document.body.querySelector('[data-test="android-enroll-qr"] svg')).not.toBeNull()
    expect(text('android-fingerprint')).toBe(PIN)
    // Pas de commande d'installation : le téléphone s'enrôle par l'application.
    expect(document.body.querySelector('[data-test="install-command"]')).toBeNull()
    // Le secret disparaît à la fermeture, QR codes compris.
    await w.setProps({ open: false })
    await waitFor(() => !document.body.querySelector('[data-test="android-enroll-qr"]'))
  })

  it('#59 : le lien affiché se révoque, puis un nouveau peut être créé', async () => {
    const fake = androidApi({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, [...RELEASES, APK])
    h.client = fake.client
    const w = await mount(EnrollmentCreateModal, { props: { open: false, android: true } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="android-create-link"]'))
    clickTest('android-create-link')
    await waitFor(() => !!document.body.querySelector('[data-test="android-revoke-link"]'))
    clickTest('android-revoke-link')
    await waitFor(() => !!document.body.querySelector('[data-test="android-link-revoked"]'))
    const revoke = fake.callsTo('POST', '/agent-download-links/{id}/revoke')[0]
    expect((revoke?.options.params as { path: { id: string } }).path.id).toBe('l1')
    // Le QR code du lien révoqué n'est plus montré ; on peut en créer un autre.
    expect(document.body.querySelector('[data-test="android-download-qr"]')).toBeNull()
    expect(document.body.querySelector('[data-test="android-create-link"]')).not.toBeNull()
  })

  it('sans APK publié, ou sans URL du plan agent : avertissements, pas de QR code trompeur', async () => {
    h.client = androidApi({ agent_url: null, server_cert_fingerprint: null }, RELEASES).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false, android: true } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="android-no-apk"]'))
    expect(document.body.querySelector('[data-test="android-enroll-qr"]')).toBeNull()
    expect(text('android-enroll-missing')).toContain('RMM_AGENT_PUBLIC_URL')
  })

  it('« Ajouter un appareil » : Android est un système de la liste, avec le même jeton', async () => {
    const fake = androidApi({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, [...RELEASES, APK])
    h.client = fake.client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    await waitFor(() => text('install-file') === 'rmm-agent.exe')
    const options = [...document.body.querySelectorAll<HTMLOptionElement>('[data-test="install-target"] option')]
    expect(options.map((o) => o.value)).toEqual(['windows-x64', 'windows-arm64', 'debian-amd64', 'debian-arm64', 'rhel-x86_64', 'rhel-aarch64', 'macos-arm64', 'macos-x64', 'android'])
    expect(options.at(-1)?.textContent).toBe('Android (téléphone, tablette)')

    chooseSystem('android')
    await waitFor(() => !!document.body.querySelector('[data-test="android-enroll-qr"] svg'))
    expect(document.body.querySelector('[data-test="android-enroll"]')).not.toBeNull()
    expect(document.body.querySelector('[data-test="agent-install"]')).toBeNull()
    expect(document.body.querySelector('[data-test="install-command"]')).toBeNull()
    expect(document.body.textContent).toContain('Ajouter un téléphone Android')
    // Un seul jeton, celui déjà créé : le secret affiché ne change pas.
    expect(fake.callsTo('POST', '/enrollment-tokens')).toHaveLength(1)
    expect(text('secret')).toBe(SECRET)

    // Retour à un poste : la commande d'installation revient, inchangée.
    chooseSystem('debian-amd64')
    await waitFor(() => text('install-file') === 'rmm-agent_0.2.0-1_amd64.deb')
    expect(document.body.querySelector('[data-test="android-enroll"]')).toBeNull()
    expect(text('install-command')).toMatch(/^sudo apt-get install -y /)
  })

  it('« Ajouter un téléphone Android » : la liste est déjà sur Android', async () => {
    h.client = androidApi({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, [...RELEASES, APK]).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false, android: true } })
    await createToken(w)
    expect(document.body.querySelector<HTMLSelectElement>('[data-test="install-target"]')?.value).toBe('android')
    expect(document.body.querySelector('[data-test="android-enroll"]')).not.toBeNull()
  })
})

function chooseSystem(key: string) {
  const select = document.body.querySelector<HTMLSelectElement>('[data-test="install-target"]')!
  select.value = key
  select.dispatchEvent(new Event('change'))
}
const text = (test: string) => document.body.querySelector(`[data-test="${test}"]`)?.textContent ?? ''

describe('Installer l’agent selon le système', () => {
  it('Debian : dernier paquet publié, empreinte, apt-get puis jeton lu au clavier', async () => {
    h.client = api({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, RELEASES).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    await waitFor(() => text('install-file') === 'rmm-agent.exe')

    chooseSystem('debian-amd64')
    await waitFor(() => text('install-file') === 'rmm-agent_0.2.0-1_amd64.deb')
    expect(text('install-sha256')).toBe(SHA)
    const command = text('install-command')
    expect(command).toMatch(/^sudo apt-get install -y \.\/rmm-agent_0\.2\.0-1_amd64\.deb && /)
    expect(command).toContain('IFS= read -rs RMM_TOKEN')
    expect(command).toContain("sudo rmm-agent install --server-url 'wss://agents.exemple.fr/agent'")
    expect(command).toContain(`--pin '${PIN}' --enrollment-token-file -`)
    expect(command).not.toContain(SECRET)
    expect(text('install-verify')).toBe('sha256sum ./rmm-agent_0.2.0-1_amd64.deb')
  })

  it('macOS : retrait de la quarantaine et installation du binaire téléchargé', async () => {
    h.client = api({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, RELEASES).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    chooseSystem('macos-arm64')
    await waitFor(() => text('install-command').startsWith('xattr'))
    const command = text('install-command')
    expect(command).toContain('chmod +x ./rmm-agent')
    expect(command).toContain('sudo ./rmm-agent install')
    expect(command).not.toContain(SECRET)
  })

  it('télécharge la version choisie par le client authentifié', async () => {
    h.client = api({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, RELEASES).client
    // Enregistrement simulé : ni lien objet réel, ni navigation du document de test.
    const createObjectURL = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:agent')
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {})
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="install-download"]'))
    document.body.querySelector<HTMLButtonElement>('[data-test="install-download"]')!.click()
    await waitFor(() => createObjectURL.mock.calls.length === 1)
    expect(h.download).toHaveBeenCalledWith(expect.objectContaining({ id: 'rel-0.2.0-windows-x86_64-binary', sha256: SHA }))
  })

  it('empreinte refusée : message, rien d’enregistré', async () => {
    h.client = api({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, RELEASES).client
    h.download = vi.fn(async () => ({ ok: false, reason: 'integrity' }))
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="install-download"]'))
    document.body.querySelector<HTMLButtonElement>('[data-test="install-download"]')!.click()
    await waitFor(() => document.body.textContent?.includes('ne correspond pas à l’empreinte publiée') ?? false)
  })

  it('aucune version publiée pour le système : avertissement', async () => {
    h.client = api({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, RELEASES).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    chooseSystem('rhel-aarch64')
    await waitFor(() => !!document.body.querySelector('[data-test="install-no-release"]'))
    expect(document.body.querySelector('[data-test="install-download"]')).toBeNull()
    // L'enrôlement seul reste proposé, une fois le paquet installé.
    expect(text('install-command')).toMatch(/^printf /)
  })
})

describe('Catalogue vide et déploiement scripté (issue #210)', () => {
  const INSTALL = { agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }

  it('administrateur de l’instance : commande d’import avec l’URL de la console en cours, sans jeton', async () => {
    h.me.value = { instance_admin: true }
    h.client = api(INSTALL, []).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="install-no-release"]'))
    expect(text('install-no-release-text')).toContain('Importez les releases publiques')
    const command = text('import-command')
    expect(command).toContain(`--from-public --api '${window.location.origin}/api/v1'`)
    expect(command).toContain('IFS= read -rs RMM_JWT')
    expect(command).not.toMatch(/--jwt|--token|RMM_JWT=|rmm_enr_/)
    expect(command).not.toContain(SECRET)
    // Prérequis et obtention du jeton d'API, avec renvoi à la doc (outils qui existent dans le dépôt).
    expect(text('import-prereq')).toContain('Node 20')
    expect(text('import-token-help')).toContain('tools/recette/api.sh login')
    expect(text('import-token-help')).toContain('tools/recette/api.sh token')
    expect(text('import-doc')).toContain('docs/exploitation/deploiement-en-masse.md')
  })

  it('autre rôle : « demandez à l’administrateur de l’instance », aucune commande d’import', async () => {
    h.me.value = { instance_admin: false }
    h.client = api(INSTALL, []).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="install-no-release"]'))
    expect(text('install-no-release-text')).toContain('demandez à l’administrateur de l’instance')
    expect(document.body.querySelector('[data-test="import-command"]')).toBeNull()
    expect(document.body.querySelector('[data-test="import-prereq"]')).toBeNull()
  })

  it('catalogue non vide : pas d’état vide ; variante non interactive à côté de la commande, sans le jeton', async () => {
    h.me.value = { instance_admin: true }
    h.client = api(INSTALL, RELEASES).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="install-download"]'))
    expect(document.body.querySelector('[data-test="install-no-release"]')).toBeNull()
    const scripted = text('scripted-command')
    expect(scripted).toContain('--enrollment-token-file \'C:\\Program Files\\rmm-enrollment\\token\'')
    // Empreinte de la version affichée, contrôlée avant exécution (issue #299).
    expect(scripted).toContain(`-ne '${SHA}'`)
    expect(scripted).toContain('Remove-Item')
    expect(scripted).not.toContain(SECRET)
    expect(text('scripted-help')).toContain('C:\\Program Files\\rmm-enrollment\\token')
    expect(text('install-command')).toMatch(/Read-Host/)
  })

  it('catalogue en cours de lecture puis illisible : pas de commande scriptée sans contrôle d’empreinte (issue #299)', async () => {
    let answer!: (r: FakeResponse) => void
    const { client } = createFakeClient({
      'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
      'GET /agent-releases': () => new Promise<FakeResponse>((resolve) => { answer = resolve }),
      'POST /enrollment-tokens': () => ok({ token: token(), secret: SECRET, install: INSTALL }, 201),
    })
    h.client = client
    const w = await mount(EnrollmentCreateModal, { props: { open: false } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="install-command"]'))
    expect(document.body.querySelector('[data-test="scripted"]')).toBeNull()
    answer(fail(503, 'unavailable'))
    await waitFor(() => !!document.body.querySelector('[data-test="install-no-release"]'))
    expect(document.body.querySelector('[data-test="scripted"]')).toBeNull()
    expect(document.body.querySelector('[data-test="install-command"]')).not.toBeNull()
  })
})

describe('Android sans APK publié, selon le rôle (issue #210)', () => {
  const INSTALL = { agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }

  it.each([
    [true, 'Importez les releases publiques'],
    [false, 'demandez à l’administrateur de l’instance'],
  ])('administrateur de l’instance : %s', async (admin, expected) => {
    h.me.value = { instance_admin: admin }
    h.client = api(INSTALL, []).client
    const w = await mount(EnrollmentCreateModal, { props: { open: false, android: true } })
    await createToken(w)
    await waitFor(() => !!document.body.querySelector('[data-test="android-no-apk"]'))
    expect(text('android-no-apk-text')).toContain(expected)
  })
})

describe('Jetons d’enrôlement', () => {
  it('liste les jetons ; seul un jeton actif est révocable', async () => {
    const fake = api({ agent_url: null, server_cert_fingerprint: null })
    h.client = fake.client
    const w = await mount(EnrollmentPage, { route: '/devices/enrollment' })
    await waitFor(() => w.findAll('[data-test="token-row"]').length === 2)
    expect(w.findAll('[data-test="revoke"]')).toHaveLength(1)
    expect(w.text()).toContain('1/5')
    expect(w.text()).toContain('Révoqué')
    expect(w.text()).not.toContain(SECRET)
  })

  it('sans la capacité manage_enrollment : écran refusé, aucune action', async () => {
    h.capabilities.value = ['view_machines']
    h.client = api({ agent_url: null, server_cert_fingerprint: null }).client
    const w = await mount(EnrollmentPage, { route: '/devices/enrollment' })
    expect(w.text()).toContain('Votre rôle ne donne pas accès à cet écran.')
    expect(w.find('[data-test="add-device"]').exists()).toBe(false)
  })
})
