// Mises à jour de l'agent (mécanisme 7) : publication d'une version **en flux brut** (PUT, paramètres en
// requête, binaire en corps), refus rendus par une clé traduite, tons des états, versions publiées
// distinctes, et présence en FR et en EN des clés construites (états, systèmes, erreurs, navigation).
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import {
  type AgentRelease,
  CAMPAIGN_LIMITS,
  CAMPAIGN_STATUSES,
  createReleasePublisher,
  isValidVersion,
  kindsFor,
  publishedVersions,
  publishErrorKey,
  publishUrl,
  RELEASE_ARCH,
  RELEASE_OS,
  shortSha,
  targetTone,
  UPDATE_TARGET_STATUSES,
} from '../../app/utils/agent-updates'
import type { UploadXhr } from '../../app/utils/package-upload'

class FakeXhr implements UploadXhr {
  static last: FakeXhr | null = null
  status = 0
  responseText = ''
  upload: UploadXhr['upload'] = { onprogress: null }
  onload: (() => void) | null = null
  onerror: (() => void) | null = null
  onabort: (() => void) | null = null
  method = ''
  url = ''
  headers: Record<string, string> = {}
  body: Blob | null = null
  constructor() {
    FakeXhr.last = this
  }
  open(method: string, url: string) {
    this.method = method
    this.url = url
  }
  setRequestHeader(name: string, value: string) {
    this.headers[name] = value
  }
  send(body: Blob) {
    this.body = body
  }
  respond(status: number, body: unknown) {
    this.status = status
    this.responseText = JSON.stringify(body)
    this.onload?.()
  }
}

const tick = () => new Promise((r) => setTimeout(r, 0))
const release = { version: '0.3.0', os_family: 'windows' as const, arch: 'x86_64' as const, notes: ' Correctifs ' }

describe('publication d’une version d’agent', () => {
  it('URL : paramètres de la version en requête, notes rognées, absentes si vides', () => {
    expect(publishUrl('https://c.test/api/v1/', release, 'rmm-agent.exe')).toBe(
      'https://c.test/api/v1/agent-releases?version=0.3.0&os_family=windows&arch=x86_64&kind=binary&file_name=rmm-agent.exe&notes=Correctifs',
    )
    expect(publishUrl('https://c.test/api/v1', { ...release, notes: '  ' }, 'a b')).toBe(
      'https://c.test/api/v1/agent-releases?version=0.3.0&os_family=windows&arch=x86_64&kind=binary&file_name=a+b',
    )
    expect(publishUrl('https://c.test/api/v1', { ...release, os_family: 'linux', kind: 'deb', notes: '' }, 'rmm-agent_0.3.0-1_amd64.deb')).toBe(
      'https://c.test/api/v1/agent-releases?version=0.3.0&os_family=linux&arch=x86_64&kind=deb&file_name=rmm-agent_0.3.0-1_amd64.deb',
    )
  })

  it('envoie le binaire brut en PUT et rend la version publiée (201)', async () => {
    const publish = createReleasePublisher({ baseUrl: 'https://c.test/api/v1', getToken: () => 'jeton', createXhr: () => new FakeXhr() })
    const file = new File([new Uint8Array(10)], 'rmm-agent.exe')
    const done = publish(release, file, () => {})
    await tick()
    const xhr = FakeXhr.last!
    expect(xhr.method).toBe('PUT')
    expect(xhr.headers).toEqual({ Authorization: 'Bearer jeton', 'Content-Type': 'application/octet-stream' })
    expect(xhr.body).toBe(file)
    const published = { id: 'r1', version: '0.3.0' }
    xhr.respond(201, published)
    await expect(done).resolves.toEqual({ ok: true, release: published })
  })

  it.each([
    [403, 'forbidden', 'agentUpdates.publish.errors.forbidden'],
    [409, 'conflict', 'agentUpdates.publish.errors.exists'],
    [413, 'too_large', 'agentUpdates.publish.errors.tooLarge'],
    [503, 'repository_unavailable', 'agentUpdates.publish.errors.unavailable'],
    [400, 'invalid', 'agentUpdates.publish.errors.invalid'],
  ])('refus %i : clé %s', async (status, code, key) => {
    const publish = createReleasePublisher({ baseUrl: 'https://c.test/api/v1', getToken: () => 'jeton', createXhr: () => new FakeXhr() })
    const done = publish(release, new File([new Uint8Array(1)], 'a'), () => {})
    await tick()
    FakeXhr.last!.respond(status, { code, message: code })
    const result = await done
    expect(result).toEqual({ ok: false, status, code })
    expect(publishErrorKey(result as { status: number })).toBe(key)
  })

  it('connexion coupée : statut 0', async () => {
    const publish = createReleasePublisher({ baseUrl: 'https://c.test/api/v1', getToken: () => 'jeton', createXhr: () => new FakeXhr() })
    const done = publish(release, new File([new Uint8Array(1)], 'a'), () => {})
    await tick()
    FakeXhr.last!.onerror?.()
    const result = await done
    expect(result).toEqual({ ok: false, status: 0 })
    expect(publishErrorKey(result as { status: number })).toBe('agentUpdates.publish.errors.network')
  })
})

describe('règles d’affichage', () => {
  it('la version suit la règle de l’agent', () => {
    for (const ok of ['0.3.0', '1.0.0-rc.1', '1.0.0+b5']) expect(isValidVersion(ok)).toBe(true)
    for (const bad of ['', '.1', '0.3 0', '0.3/x', '9'.repeat(65)]) expect(isValidVersion(bad)).toBe(false)
  })

  it('chaque état a un ton : succès, échec, en cours ou neutre', () => {
    expect(targetTone('succeeded')).toBe('ok')
    for (const s of ['rejected', 'rolled_back', 'failed'] as const) expect(targetTone(s)).toBe('err')
    for (const s of ['sent', 'downloading', 'verified', 'awaiting_user'] as const) expect(targetTone(s)).toBe('active')
    for (const s of ['pending', 'unsupported', 'skipped', 'cancelled'] as const) expect(targetTone(s)).toBe('neutral')
  })

  it('une campagne expire à son échéance : 7 jours par défaut, de 1 heure à 90 jours (bornes du serveur)', () => {
    expect(CAMPAIGN_LIMITS.deadlineHours).toEqual({ min: 1, max: 2160, default: 168 })
    expect(CAMPAIGN_STATUSES).toContain('expired')
  })

  it('versions publiées distinctes, la plus récente d’abord, retirées et paquets seuls exclus', () => {
    const r = (version: string, published_at: string, retired_at: string | null = null, kind = 'binary') => ({ version, published_at, retired_at, kind }) as AgentRelease
    expect(publishedVersions([
      r('0.2.0', '2026-01-01T00:00:00Z'),
      r('0.3.0', '2026-02-01T00:00:00Z'),
      r('0.3.0', '2026-02-02T00:00:00Z'),
      r('0.4.0', '2026-03-01T00:00:00Z', '2026-03-02T00:00:00Z'),
      // Un paquet .deb seul n'est pas une version de campagne (ADR 0015).
      r('0.5.0', '2026-04-01T00:00:00Z', null, 'deb'),
    ])).toEqual(['0.3.0', '0.2.0'])
  })

  it('paquets deb et rpm : Linux seulement', () => {
    expect(kindsFor('linux')).toEqual(['binary', 'deb', 'rpm'])
    expect(kindsFor('windows')).toEqual(['binary'])
    expect(kindsFor('macos')).toEqual(['binary'])
    // Android : l'APK seulement (lot 13, ADR 0020).
    expect(kindsFor('android')).toEqual(['binary'])
    expect(shortSha('ab'.repeat(32))).toBe('abababababab…')
  })
})

type Tree = { [key: string]: string | Tree }
const load = (code: string): Tree => JSON.parse(readFileSync(new URL(`../../i18n/locales/${code}.json`, import.meta.url), 'utf8')) as Tree
function has(tree: Tree, key: string): boolean {
  let node: string | Tree | undefined = tree
  for (const part of key.split('.')) {
    if (typeof node !== 'object' || node === null) return false
    node = node[part]
  }
  return typeof node === 'string' && node.trim() !== ''
}

const keys = [
  'nav.agentUpdates',
  'packages.tabs.agentUpdates',
  ...CAMPAIGN_STATUSES.map((s) => `agentUpdates.status.${s}`),
  ...UPDATE_TARGET_STATUSES.map((s) => `agentUpdates.targetStatus.${s}`),
  ...RELEASE_OS.map((o) => `agentUpdates.os.${o}`),
  ...RELEASE_ARCH.map((a) => `agentUpdates.arch.${a}`),
  ...(['binary', 'deb', 'rpm'] as const).map((k) => `agentUpdates.kind.${k}`),
  'agentUpdates.releases.kind',
  'agentUpdates.publish.kindHelp',
  ...[0, 400, 403, 409, 413, 503, 500].map((status) => publishErrorKey({ status })),
  'agentUpdates.form.deadline',
  'agentUpdates.form.deadlineHelp',
  'agentUpdates.form.problems.deadline',
  'agentUpdates.detail.deadline',
  'agentUpdates.detail.expired',
]

describe('clés construites des mises à jour de l’agent', () => {
  it.each(['fr', 'en'])('%s', (code) => {
    const tree = load(code)
    expect(keys.filter((k) => !has(tree, k))).toEqual([])
  })
})
