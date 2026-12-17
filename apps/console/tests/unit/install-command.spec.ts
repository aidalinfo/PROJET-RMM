// Commandes d'installation de l'agent par système : le jeton ne figure jamais dans la commande (S11),
// il est lu au clavier puis passé sur l'entrée standard ; URL et empreinte viennent du serveur.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import {
  agentServerUrl,
  ANDROID_ENROLL_SCHEME,
  apkDownloadUrl,
  buildAndroidEnrollmentUri,
  buildInstallCommand,
  buildImportCommand,
  buildLinuxInstallCommand,
  buildMacosInstallCommand,
  buildScriptedInstallCommand,
  buildTargetInstallCommand,
  buildVerifyCommand,
  compareVersions,
  deriveApiUrl,
  INSTALL_TARGETS,
  latestAndroidApk,
  latestFor,
  normalizeFingerprint,
  psDoubleQuote,
  type PublishedFile,
  shQuote,
} from '../../app/utils/install-command'

const PIN = 'ab'.repeat(32)

describe('agentServerUrl', () => {
  it('ajoute le chemin du WebSocket des agents quand il manque', () => {
    expect(agentServerUrl('wss://agents.exemple.fr')).toBe('wss://agents.exemple.fr/agent')
    expect(agentServerUrl('wss://agents.exemple.fr:8443/')).toBe('wss://agents.exemple.fr:8443/agent')
  })

  it('garde un chemin déjà donné', () => {
    expect(agentServerUrl('wss://rmm.exemple.fr:8443/agent')).toBe('wss://rmm.exemple.fr:8443/agent')
  })

  it('ne double pas `/agent` quand le serveur le donne déjà (RMM_AGENT_PUBLIC_URL de la recette)', () => {
    expect(agentServerUrl('wss://agents.rmm.localhost/agent')).toBe('wss://agents.rmm.localhost/agent')
    expect(agentServerUrl(' wss://agents.rmm.localhost/agent ')).toBe('wss://agents.rmm.localhost/agent')
    expect(buildInstallCommand({ agent_url: 'wss://agents.rmm.localhost/agent', server_cert_fingerprint: PIN }, 'x')).toContain("--server-url 'wss://agents.rmm.localhost/agent'")
  })

  it('refuse ce qui n’est pas du wss', () => {
    expect(agentServerUrl('ws://agents.exemple.fr')).toBeNull()
    expect(agentServerUrl('https://agents.exemple.fr')).toBeNull()
    expect(agentServerUrl('pas une url')).toBeNull()
  })
})

describe('buildInstallCommand', () => {
  it('lit le jeton au clavier et le passe sur l’entrée standard', () => {
    const cmd = buildInstallCommand({ agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }, 'Jeton d’enrôlement')
    expect(cmd).toBe(`$token = Read-Host -Prompt "Jeton d’enrôlement"; $token | .\\rmm-agent.exe install --server-url 'wss://agents.exemple.fr/agent' --pin '${PIN}' --enrollment-token-file -`)
    expect(cmd).toMatch(/--enrollment-token-file -$/)
  })

  it('invite entre guillemets doubles : apostrophes droites et typographiques sans effet', () => {
    const cmd = (prompt: string) => buildInstallCommand({ agent_url: 'wss://a.exemple.fr/agent', server_cert_fingerprint: PIN }, prompt)
    expect(cmd("Jeton d'enrôlement")).toContain(`-Prompt "Jeton d'enrôlement";`)
    expect(cmd('Jeton d’enrôlement')).toContain('-Prompt "Jeton d’enrôlement";')
  })

  it('pas de commande trompeuse sans URL ou sans empreinte valide', () => {
    expect(buildInstallCommand({ agent_url: null, server_cert_fingerprint: PIN }, 'x')).toBeNull()
    expect(buildInstallCommand({ agent_url: 'wss://a.exemple.fr', server_cert_fingerprint: null }, 'x')).toBeNull()
    expect(buildInstallCommand({ agent_url: 'wss://a.exemple.fr', server_cert_fingerprint: "ab'; rm" }, 'x')).toBeNull()
  })
})

const INFO = { agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }
const URL_ARG = "--server-url 'wss://agents.exemple.fr/agent'"
const ENROLL = `printf '%s' 'Jeton : ' && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo`
const TAIL = `install ${URL_ARG} --pin '${PIN}' --enrollment-token-file -; unset RMM_TOKEN`

describe('psDoubleQuote', () => {
  it('échappe guillemets droits et typographiques, `$` et accent grave', () => {
    expect(psDoubleQuote('Jeton d’enrôlement')).toBe('"Jeton d’enrôlement"')
    expect(psDoubleQuote('a"b“c”d„e$f`g')).toBe('"a`"b`“c`”d`„e`$f``g"')
  })
})

describe('shQuote', () => {
  it('entoure d’apostrophes et échappe celles du texte', () => {
    expect(shQuote('abc')).toBe("'abc'")
    expect(shQuote("Jeton d'enrôlement")).toBe(`'Jeton d'\\''enrôlement'`)
  })
})

describe('buildLinuxInstallCommand', () => {
  it('.deb : apt-get installe le paquet, puis l’agent lit le jeton sur l’entrée standard', () => {
    expect(buildLinuxInstallCommand(INFO, 'deb', 'rmm-agent_0.2.0-1_amd64.deb', 'Jeton')).toBe(
      `sudo apt-get install -y ./rmm-agent_0.2.0-1_amd64.deb && ${ENROLL} rmm-agent ${TAIL}`,
    )
  })

  it('.rpm : dnf', () => {
    expect(buildLinuxInstallCommand(INFO, 'rpm', 'rmm-agent-0.2.0-1.x86_64.rpm', 'Jeton')).toBe(
      `sudo dnf install -y ./rmm-agent-0.2.0-1.x86_64.rpm && ${ENROLL} rmm-agent ${TAIL}`,
    )
  })

  it('sans paquet publié : l’enrôlement seul', () => {
    expect(buildLinuxInstallCommand(INFO, 'deb', null, 'Jeton')).toBe(`${ENROLL} rmm-agent ${TAIL}`)
  })

  it('refuse un nom de fichier à échapper et l’absence d’URL ou d’empreinte', () => {
    expect(buildLinuxInstallCommand(INFO, 'deb', 'a b.deb', 'Jeton')).toBeNull()
    expect(buildLinuxInstallCommand(INFO, 'deb', '$(rm -rf).deb', 'Jeton')).toBeNull()
    expect(buildLinuxInstallCommand({ agent_url: null, server_cert_fingerprint: PIN }, 'deb', 'a.deb', 'Jeton')).toBeNull()
  })
})

describe('buildMacosInstallCommand', () => {
  it('retire la quarantaine, rend exécutable, puis installe avec le jeton sur l’entrée standard', () => {
    expect(buildMacosInstallCommand(INFO, 'rmm-agent', 'Jeton')).toBe(
      `xattr -d com.apple.quarantine ./rmm-agent 2>/dev/null; chmod +x ./rmm-agent && ${ENROLL} ./rmm-agent ${TAIL}`,
    )
  })
})

describe('buildTargetInstallCommand', () => {
  it.each(INSTALL_TARGETS.map((t) => [t.key, t] as const))('%s : une ligne, jeton jamais en argument', (_, target) => {
    const name = target.kind === 'deb' ? 'rmm-agent_1.0.0-1_amd64.deb' : target.kind === 'rpm' ? 'rmm-agent-1.0.0-1.x86_64.rpm' : target.defaultFileName
    const cmd = buildTargetInstallCommand(INFO, target, name, 'Jeton')
    expect(cmd).not.toBeNull()
    expect(cmd).not.toContain('\n')
    expect(cmd).toContain("'wss://agents.exemple.fr/agent'")
    expect(cmd).toContain(`'${PIN}'`)
    expect(cmd).toMatch(/--enrollment-token-file -(; unset RMM_TOKEN)?$/)
    expect(cmd).not.toMatch(/--enrollment-token(?!-file -)/)
  })

  it('Windows garde la commande PowerShell historique', () => {
    expect(buildTargetInstallCommand(INFO, INSTALL_TARGETS[0]!, null, 'Jeton')).toBe(buildInstallCommand(INFO, 'Jeton'))
  })
})

describe('buildVerifyCommand', () => {
  it('affiche le SHA-256 avec l’outil du système', () => {
    expect(buildVerifyCommand('windows', 'rmm-agent.exe')).toBe('(Get-FileHash .\\rmm-agent.exe -Algorithm SHA256).Hash.ToLower()')
    expect(buildVerifyCommand('linux', 'a.deb')).toBe('sha256sum ./a.deb')
    expect(buildVerifyCommand('macos', 'rmm-agent')).toBe('shasum -a 256 ./rmm-agent')
    expect(buildVerifyCommand('linux', 'a;b')).toBeNull()
  })
})

describe('dernière version publiée', () => {
  it('ordre SemVer, pré-versions avant la version finale', () => {
    expect(compareVersions('0.10.0', '0.9.0')).toBeGreaterThan(0)
    expect(compareVersions('1.0.0', '1.0.0-rc.2')).toBeGreaterThan(0)
    expect(compareVersions('1.0.0-rc.10', '1.0.0-rc.2')).toBeGreaterThan(0)
    expect(compareVersions('1.0.0', '1.0.0')).toBe(0)
  })

  it('choisit la plus haute version active du bon système, architecture et type', () => {
    const f = (version: string, extra: Partial<PublishedFile> = {}): PublishedFile => ({
      id: version, version, os_family: 'linux', arch: 'x86_64', kind: 'deb', file_name: `${version}.deb`, sha256: 'ab', size_bytes: 1, retired_at: null, ...extra,
    })
    const debAmd64 = INSTALL_TARGETS.find((t) => t.key === 'debian-amd64')!
    const releases = [
      f('0.9.0'),
      f('0.10.0'),
      f('0.11.0', { retired_at: '2026-01-01T00:00:00Z' }),
      f('0.12.0', { kind: 'rpm' }),
      f('0.13.0', { arch: 'aarch64' }),
      f('0.14.0', { kind: 'binary' }),
    ]
    expect(latestFor(releases, debAmd64)?.version).toBe('0.10.0')
    expect(latestFor([], debAmd64)).toBeNull()
  })
})

describe('libellés des systèmes', () => {
  it.each(['fr', 'en'])('%s', (code) => {
    const tree = JSON.parse(readFileSync(new URL(`../../i18n/locales/${code}.json`, import.meta.url), 'utf8'))
    const install = tree.enrollment.install
    for (const t of INSTALL_TARGETS) expect(typeof install.targets[t.key]).toBe('string')
    for (const os of ['windows', 'linux', 'macos']) {
      expect(typeof install.title[os]).toBe('string')
      expect(typeof install.help[os]).toBe('string')
    }
    for (const reason of ['network', 'forbidden', 'not_found', 'unavailable', 'integrity', 'generic']) {
      expect(typeof install.download.errors[reason]).toBe('string')
    }
  })
})

describe('enrôlement d’un téléphone Android par QR code (ADR 0020)', () => {
  const FP = 'AB:CD:' + 'ef'.repeat(30)
  const info = { agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: FP }

  it('contenu `rmm-enroll:v1?url=…&fp=…&token=…`, valeurs encodées, empreinte normalisée', () => {
    const uri = buildAndroidEnrollmentUri(info, 'rmm_enr_Abc-_9')
    expect(ANDROID_ENROLL_SCHEME).toBe('rmm-enroll:v1')
    expect(uri).toBe(`rmm-enroll:v1?url=${encodeURIComponent('wss://agents.exemple.fr/agent')}&fp=abcd${'ef'.repeat(30)}&token=rmm_enr_Abc-_9`)
    // Lu comme une URL par l'agent : chaque paramètre se relit tel quel.
    const parsed = new URL(uri!.replace('rmm-enroll:v1', 'https://x/'))
    expect(parsed.searchParams.get('url')).toBe('wss://agents.exemple.fr/agent')
    expect(parsed.searchParams.get('fp')).toHaveLength(64)
    expect(parsed.searchParams.get('token')).toBe('rmm_enr_Abc-_9')
    // Un caractère réservé dans le jeton est encodé.
    expect(buildAndroidEnrollmentUri(info, 'a&b=c')).toContain('token=a%26b%3Dc')
  })

  it('jamais de QR code trompeur : URL, empreinte ou jeton manquants ou invalides', () => {
    expect(buildAndroidEnrollmentUri({ ...info, agent_url: null }, 'rmm_enr_x')).toBeNull()
    expect(buildAndroidEnrollmentUri({ ...info, agent_url: 'https://agents.exemple.fr' }, 'rmm_enr_x')).toBeNull()
    expect(buildAndroidEnrollmentUri({ ...info, server_cert_fingerprint: 'abcd' }, 'rmm_enr_x')).toBeNull()
    expect(buildAndroidEnrollmentUri(info, '  ')).toBeNull()
    expect(normalizeFingerprint('zz'.repeat(32))).toBeNull()
    expect(normalizeFingerprint(` ${'AA'.repeat(32)} `)).toBe('aa'.repeat(32))
  })

  it('dernier APK publié (SemVer, retirés exclus) et URL absolue du lien sans compte', () => {
    const apk = (version: string, extra: Partial<PublishedFile> = {}) => ({ id: version, version, os_family: 'android', arch: 'aarch64', kind: 'binary', file_name: 'rmm-agent.apk', sha256: '', size_bytes: 1, ...extra }) as unknown as PublishedFile
    const releases = [apk('0.4.0'), apk('0.10.0'), apk('0.11.0', { retired_at: '2026-12-01T00:00:00Z' }), { ...apk('9.0.0'), os_family: 'windows' } as PublishedFile]
    expect(latestAndroidApk(releases)?.version).toBe('0.10.0')
    expect(latestAndroidApk([])).toBeNull()
    expect(apkDownloadUrl('https://console.exemple.fr/api/v1', '/api/v1/agent-downloads/rmm_apk_x')).toBe('https://console.exemple.fr/api/v1/agent-downloads/rmm_apk_x')
    expect(apkDownloadUrl('https://console.exemple.fr/api/v1', 'javascript:alert(1)')).toBeNull()
  })
})

describe('variante non interactive (déploiement scripté, issue #210)', () => {
  const info = { agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }
  const target = (key: string) => INSTALL_TARGETS.find((x) => x.key === key)!
  const SECRET = 'rmm_enr_S3cr3t-Value'

  it('Windows : jeton lu dans un fichier, supprimé ensuite même en cas d’échec, sans saisie', () => {
    const command = buildScriptedInstallCommand(info, target('windows-x64'), 'rmm-agent.exe')
    expect(command).toBe(`try { .\\rmm-agent.exe install --server-url 'wss://agents.exemple.fr/agent' --pin '${PIN}' --enrollment-token-file 'C:\\ProgramData\\rmm-enrollment.token' } finally { Remove-Item -Force -ErrorAction SilentlyContinue 'C:\\ProgramData\\rmm-enrollment.token' }`)
    expect(command).not.toMatch(/Read-Host|--enrollment-token-file -/)
  })

  it('Linux : paquet puis enrôlement par fichier, fichier supprimé ; sans paquet, enrôlement seul', () => {
    expect(buildScriptedInstallCommand(info, target('debian-amd64'), 'rmm-agent_0.16.0-1_amd64.deb')).toBe(
      `sudo apt-get install -y ./rmm-agent_0.16.0-1_amd64.deb && sudo rmm-agent install --server-url 'wss://agents.exemple.fr/agent' --pin '${PIN}' --enrollment-token-file '/etc/rmm-enrollment.token'; sudo rm -f '/etc/rmm-enrollment.token'`,
    )
    expect(buildScriptedInstallCommand(info, target('rhel-x86_64'), 'rmm-agent-0.16.0-1.x86_64.rpm')).toMatch(/^sudo dnf install -y \.\/rmm-agent-0\.16\.0-1\.x86_64\.rpm && /)
    expect(buildScriptedInstallCommand(info, target('rhel-x86_64'), null)).toMatch(/^sudo rmm-agent install /)
  })

  it('macOS : quarantaine retirée, enrôlement par fichier, fichier supprimé', () => {
    const command = buildScriptedInstallCommand(info, target('macos-arm64'), 'rmm-agent')
    expect(command).toMatch(/^xattr -d com\.apple\.quarantine \.\/rmm-agent 2>\/dev\/null; chmod \+x \.\/rmm-agent && sudo \.\/rmm-agent install /)
    expect(command).toMatch(/--enrollment-token-file '\/etc\/rmm-enrollment\.token'; sudo rm -f '\/etc\/rmm-enrollment\.token'$/)
  })

  it('chemin du fichier de jeton personnalisé, protégé par les guillemets du shell', () => {
    expect(buildScriptedInstallCommand(info, target('debian-amd64'), null, '/srv/o\'brien/jeton')).toContain(`'/srv/o'\\''brien/jeton'`)
  })

  it('jamais le jeton dans le texte ; null sans URL ou empreinte, ou avec un nom de fichier douteux', () => {
    for (const t of INSTALL_TARGETS) expect(buildScriptedInstallCommand(info, t, t.defaultFileName ?? 'rmm-agent.deb') ?? '').not.toContain(SECRET)
    expect(buildScriptedInstallCommand({ ...info, agent_url: null }, target('windows-x64'), null)).toBeNull()
    expect(buildScriptedInstallCommand({ ...info, server_cert_fingerprint: null }, target('debian-amd64'), null)).toBeNull()
    expect(buildScriptedInstallCommand(info, target('windows-x64'), 'a b.exe')).toBeNull()
    expect(buildScriptedInstallCommand(info, target('macos-arm64'), '; rm -rf')).toBeNull()
  })
})

describe('import des releases publiques (issue #210)', () => {
  it('URL de l’API dérivée de la console en cours : base configurée, sinon origine', () => {
    expect(deriveApiUrl('', 'https://console.exemple.fr')).toBe('https://console.exemple.fr/api/v1')
    expect(deriveApiUrl(undefined, 'https://console.exemple.fr/')).toBe('https://console.exemple.fr/api/v1')
    expect(deriveApiUrl('https://api.exemple.fr/', 'https://console.exemple.fr')).toBe('https://api.exemple.fr/api/v1')
    expect(deriveApiUrl('', 'http://localhost:3000')).toBe('http://localhost:3000/api/v1')
    expect(deriveApiUrl('', 'pas une url')).toBeNull()
    expect(deriveApiUrl('ftp://x.test', 'https://c.test')).toBeNull()
  })

  it('commande d’import : jeton lu sans écho, jamais en argument', () => {
    const command = buildImportCommand('https://console.exemple.fr/api/v1', 'Jeton d’API')
    expect(command).toBe(`printf '%s' 'Jeton d’API : ' && IFS= read -rs RMM_JWT && echo && export RMM_JWT && node tools/release/publish-agents.mjs --from-public --api 'https://console.exemple.fr/api/v1'; unset RMM_JWT`)
    expect(command).not.toMatch(/--jwt|--token|RMM_JWT=/)
    expect(buildImportCommand(null, 'x')).toBeNull()
  })
})
