// Règles des écrans du lot 5 sans interface : saisie d'une version selon son type (MSI, EXE silencieux,
// winget), traduction des refus du dépôt de fichier, relance (critère 2), fenêtres qui passent minuit,
// liens depuis la liste des appareils.
import type { Schemas } from '@rmm/api-client'
import { describe, expect, it } from 'vitest'

import {
  deploymentLink,
  argsRepeatInstaller,
  draftFromVersion,
  emptyVersionDraft,
  isHourMinute,
  isWingetId,
  isWingetSource,
  linuxPackageFamily,
  localInputToIso,
  parseArgs,
  parseExitCodes,
  retryableCount,
  retryErrorKey,
  succeededCount,
  timeZones,
  uploadErrorKey,
  versionBody,
  versionProblems,
  versionUpdateBody,
  windowEnd,
  windowDeleted,
} from '../../app/utils/packages'

describe('saisie d’une version', () => {
  it('correction : la saisie reprend la version, le corps garde tout sauf le type', () => {
    const exe: Schemas['PackageVersionDto'] = { id: 'v1', package_id: 'p1', kind: 'exe', version: '26.06', install_args: ['/s', '/D=C:\\7z'], success_exit_codes: [0, 3010], timeout_secs: 3600, winget_id: null, winget_version: null, winget_source: null, file_name: '7z.exe', sha256: null, size_bytes: null, uploaded_at: null, ready: true, created_by: 'u1', created_at: '2026-11-30T10:00:00Z', retired_at: null }
    const draft = draftFromVersion(exe)
    expect(draft).toMatchObject({ kind: 'exe', version: '26.06', args: '/s\n/D=C:\\7z', exitCodes: '0, 3010', timeoutSecs: 3600 })
    expect(versionProblems(draft)).toEqual([])
    const body = versionUpdateBody({ ...draft, args: '/S' })
    expect(body).toEqual({ version: '26.06', install_args: ['/S'], success_exit_codes: [0, 3010], timeout_secs: 3600 })
    expect('kind' in body).toBe(false)
    const winget = draftFromVersion({ ...exe, kind: 'winget', install_args: [], winget_id: '9NBLGGH4NNS1', winget_source: 'msstore' })
    expect(versionUpdateBody(winget)).toEqual({ version: '26.06', winget_id: '9NBLGGH4NNS1', winget_source: 'msstore', success_exit_codes: [0, 3010], timeout_secs: 3600 })
  })

  it('MSI : arguments facultatifs, un par ligne', () => {
    const draft = { ...emptyVersionDraft('msi'), version: ' 24.08 ', args: 'ALLUSERS=1\n\n  REBOOT=ReallySuppress  ' }
    expect(versionProblems(draft)).toEqual([])
    expect(versionBody(draft)).toEqual({ kind: 'msi', version: '24.08', install_args: ['ALLUSERS=1', 'REBOOT=ReallySuppress'], success_exit_codes: [], timeout_secs: 3600 })
  })

  it('EXE : les arguments silencieux sont obligatoires', () => {
    const draft = { ...emptyVersionDraft('exe'), version: '1.0' }
    expect(versionProblems(draft)).toEqual(['args'])
    expect(versionBody({ ...draft, args: '/S' })).toMatchObject({ kind: 'exe', install_args: ['/S'] })
  })

  it('EXE : avertit quand un argument reprend l’installeur, sans bloquer l’envoi (#339)', () => {
    const repeats = (args: string, fileName?: string | null) => argsRepeatInstaller({ kind: 'exe', args }, fileName)
    expect(repeats('OCS-Agent.exe\n/S', 'ocs-agent.exe')).toBe(true)
    expect(repeats('"C:\\Temp\\OCS-Agent.exe" /S', 'OCS-Agent.exe')).toBe(true)
    expect(repeats('/launch=setup.exe', 'setup.exe')).toBe(true)
    // Fichier pas encore déposé : son nom est inconnu.
    expect(repeats('Mon Setup.exe /S')).toBe(true)
    expect(repeats('/S\n/D=C:\\app\\outil.exe', 'setup.exe')).toBe(false)
    expect(repeats('/S\n--quiet', 'setup.exe')).toBe(false)
    expect(argsRepeatInstaller({ kind: 'msi', args: 'setup.exe' }, 'setup.exe')).toBe(false)
    expect(versionProblems({ ...emptyVersionDraft('exe'), version: '1', args: 'setup.exe' })).toEqual([])
  })

  it('winget : identifiant exact, version facultative, aucun argument envoyé', () => {
    const draft = { ...emptyVersionDraft('winget'), version: '24.08', wingetId: '7zip 7zip' }
    expect(versionProblems(draft)).toEqual(['wingetId'])
    const ok = { ...draft, wingetId: ' 7zip.7zip ', exitCodes: '0, 3010 0' }
    expect(versionProblems(ok)).toEqual([])
    expect(versionBody(ok)).toEqual({ kind: 'winget', version: '24.08', winget_id: '7zip.7zip', success_exit_codes: [0, 3010], timeout_secs: 3600 })
    expect(versionBody({ ...ok, wingetVersion: '24.08.0' }).winget_version).toBe('24.08.0')
  })

  it('winget : source facultative, omise si vide (l’agent prend winget), un seul mot sinon', () => {
    const ok = { ...emptyVersionDraft('winget'), version: '1', wingetId: 'Notepad++.Notepad++' }
    expect(versionBody(ok).winget_source).toBeUndefined()
    expect(versionBody({ ...ok, wingetSource: '  ' }).winget_source).toBeUndefined()
    expect(versionBody({ ...ok, wingetSource: ' msstore ' }).winget_source).toBe('msstore')
    expect(versionProblems({ ...ok, wingetSource: 'msstore' })).toEqual([])
    for (const bad of ['--force', 'ms store', 'a"b']) {
      expect(versionProblems({ ...ok, wingetSource: bad })).toEqual(['wingetSource'])
    }
    expect(isWingetSource('')).toBe(true)
  })

  it('winget : identifiant du Microsoft Store (sans point) accepté avec une source autre que winget', () => {
    const store = { ...emptyVersionDraft('winget'), version: '1', wingetId: '9NBLGGH4NNS1', wingetSource: 'msstore' }
    expect(versionProblems(store)).toEqual([])
    expect(versionBody(store)).toMatchObject({ winget_id: '9NBLGGH4NNS1', winget_source: 'msstore' })
    expect(versionProblems({ ...store, wingetSource: '' })).toEqual(['wingetId'])
    expect(versionProblems({ ...store, wingetSource: 'winget' })).toEqual(['wingetId'])
    for (const bad of ['9NBL GGH4NNS1', '-9NBLGGH4NNS1', '9NBL"GGH4NNS1', '']) {
      expect(versionProblems({ ...store, wingetId: bad })).toEqual(['wingetId'])
    }
    expect(isWingetId('9NBLGGH4NNS1', 'msstore')).toBe(true)
    expect(isWingetId('9NBLGGH4NNS1')).toBe(false)
    expect(isWingetId('7zip.7zip', 'msstore')).toBe(true)
  })

  it('codes de retour et délai validés', () => {
    expect(parseExitCodes('')).toEqual([])
    expect(parseExitCodes('0;1641 -1')).toEqual([0, 1641, -1])
    expect(parseExitCodes('0, abc')).toBeNull()
    expect(versionProblems({ ...emptyVersionDraft('msi'), version: '1', exitCodes: 'x', timeoutSecs: 0 })).toEqual(['exitCodes', 'timeout'])
    expect(parseArgs('  \n')).toEqual([])
    expect(isWingetId('Microsoft.PowerToys')).toBe(true)
    expect(isWingetId('powertoys')).toBe(false)
  })
})

describe('refus du dépôt de fichier', () => {
  it.each([
    [413, 'too_large', 'packages.upload.errors.tooLarge'],
    [413, undefined, 'packages.upload.errors.tooLarge'],
    [409, 'quota_exceeded', 'packages.upload.errors.quota'],
    [409, 'upload_in_progress', 'packages.upload.errors.busy'],
    [409, 'uploads_busy', 'packages.upload.errors.busy'],
    [400, 'upload_timeout', 'packages.upload.errors.network'],
    [409, 'conflict', 'packages.upload.errors.alreadyUploaded'],
    [503, 'repository_unavailable', 'packages.upload.errors.unavailable'],
    [400, 'invalid', 'packages.upload.errors.invalid'],
    [0, undefined, 'packages.upload.errors.network'],
    [403, 'forbidden', 'parc.errors.forbidden'],
  ])('%i %s → %s', (status, code, key) => {
    expect(uploadErrorKey(status, code)).toBe(key)
  })
})

describe('déploiements', () => {
  const counts = { total: 10, succeeded: 4, succeeded_reboot_required: 1, failed: 2, offline: 1, pending: 1, running: 1, cancelled: 0 }

  it('une relance ne reprend que les machines en échec ou hors ligne', () => {
    expect(retryableCount(counts)).toBe(3)
    expect(succeededCount(counts)).toBe(5)
  })

  it('liens depuis la liste des appareils', () => {
    expect(deploymentLink(['a', 'b'])).toBe('/deployments/new?machines=a%2Cb')
    expect(deploymentLink(['a'], { kind: 'windows_updates' })).toBe('/deployments/new?machines=a&kind=updates')
    expect(deploymentLink([], { versionId: 'v1' })).toBe('/deployments/new?version=v1')
    expect(deploymentLink([])).toBe('/deployments/new')
  })

  it('date de départ saisie dans l’heure du navigateur, envoyée en RFC 3339', () => {
    expect(localInputToIso('')).toBeNull()
    expect(localInputToIso('n’importe quoi')).toBeNull()
    expect(localInputToIso('2026-12-01T22:00')).toBe(new Date('2026-12-01T22:00').toISOString())
  })
})

describe('fenêtres de maintenance', () => {
  it('heure de fermeture, y compris après minuit', () => {
    expect(windowEnd('22:00', 120)).toEqual({ time: '00:00', nextDay: true })
    expect(windowEnd('22:30', 300)).toEqual({ time: '03:30', nextDay: true })
    expect(windowEnd('08:00', 90)).toEqual({ time: '09:30', nextDay: false })
  })

  it('heure HH:MM et fuseaux proposés (UTC toujours présent)', () => {
    expect(isHourMinute('22:00')).toBe(true)
    expect(isHourMinute('24:00')).toBe(false)
    expect(isHourMinute('9:00')).toBe(false)
    const zones = timeZones()
    expect(zones).toContain('UTC')
    expect(zones).toContain('Europe/Paris')
  })
})

describe('relance d’un déploiement dont la fenêtre a été supprimée', () => {
  const journal = [{ kind: 'created' }, { kind: 'failed' }, { kind: 'window_deleted' }]

  it('le journal signale la fenêtre supprimée', () => {
    expect(windowDeleted(journal)).toBe(true)
    expect(windowDeleted([{ kind: 'created' }, { kind: 'completed' }])).toBe(false)
    expect(windowDeleted([])).toBe(false)
  })

  it('le refus 409 du serveur reçoit un message traduit propre à sa cause', () => {
    const conflict = { code: 'conflict', message: 'fenêtre de maintenance supprimée : créez un nouveau déploiement' }
    expect(retryErrorKey(conflict, { status: 'completed', windowDeleted: true })).toBe('deployments.retry.windowDeleted')
    expect(retryErrorKey(conflict, { status: 'cancelled', windowDeleted: false })).toBe('deployments.retry.conflict')
    // Cause inconnue : message commun des conflits, jamais le texte brut du serveur.
    expect(retryErrorKey(conflict, { status: 'completed', windowDeleted: false })).toBe('parc.errors.conflict')
  })

  it('les autres erreurs suivent la traduction commune', () => {
    expect(retryErrorKey({ code: 'forbidden', message: 'x' }, { status: 'completed', windowDeleted: true })).toBe('parc.errors.forbidden')
    expect(retryErrorKey(new TypeError('fetch failed'), { status: 'completed', windowDeleted: true })).toBe('parc.errors.generic')
  })
})

describe('famille de paquets d’une distribution Linux', () => {
  it('Debian et Ubuntu en .deb ; Rocky, AlmaLinux et Fedora en .rpm ; les autres inconnues', () => {
    expect(linuxPackageFamily('Debian GNU/Linux')).toBe('deb')
    expect(linuxPackageFamily('Ubuntu')).toBe('deb')
    expect(linuxPackageFamily('Rocky Linux')).toBe('rpm')
    expect(linuxPackageFamily('AlmaLinux')).toBe('rpm')
    expect(linuxPackageFamily('Fedora Linux')).toBe('rpm')
    expect(linuxPackageFamily('openSUSE Leap')).toBeNull()
    expect(linuxPackageFamily(null)).toBeNull()
  })
})
