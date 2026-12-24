// Commandes d'installation de l'agent par système : le jeton ne figure jamais dans la commande (S11),
// il est lu au clavier puis passé sur l'entrée standard ; URL et empreinte viennent du serveur.
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, beforeEach, describe, expect, it } from 'vitest'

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
  TOKEN_FILE_PATHS,
  WINDOWS_PRIVATE_DIR_SDDL,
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

describe('variante non interactive (déploiement scripté, issues #210 et #299)', () => {
  const info = { agent_url: 'wss://agents.exemple.fr', server_cert_fingerprint: PIN }
  const target = (key: string) => INSTALL_TARGETS.find((x) => x.key === key)!
  const SHA = '0f'.repeat(32)
  const MESSAGES = { tokenFolder: 'Dossier d’un "autre" compte', folderExists: 'Existe déjà', hashMismatch: 'Empreinte de l’agent inattendue', installFailed: 'Échec, code' }
  const build = (key: string, file: { file_name: string; sha256: string } | null) => buildScriptedInstallCommand(info, target(key), file, MESSAGES)
  const FILES: Record<string, string> = { binary: 'rmm-agent', deb: 'rmm-agent_1.0.0-1_amd64.deb', rpm: 'rmm-agent-1.0.0-1.x86_64.rpm' }

  it('aucun chemin prévisible dans un dossier où un compte standard peut créer', () => {
    expect(TOKEN_FILE_PATHS.windows).toMatch(/^C:\\Program Files\\/)
    for (const os of ['linux', 'macos'] as const) expect(TOKEN_FILE_PATHS[os]).toMatch(/^\/etc\//)
    for (const t of INSTALL_TARGETS) {
      const command = build(t.key, { file_name: FILES[t.kind]!, sha256: SHA })!
      expect(command).not.toMatch(/ProgramData|\$env:TEMP|Windows\\Temp/i)
      // Sous /tmp, seulement le modèle aléatoire de mktemp.
      expect(command.replace('mktemp -d /tmp/rmm-install.XXXXXXXXXX', '')).not.toContain('/tmp')
    }
  })

  it('Windows : dossier du jeton contrôlé, dossier neuf fermé dès sa création, empreinte avant exécution', () => {
    const command = build('windows-x64', { file_name: 'rmm-agent.exe', sha256: SHA.toUpperCase() })!
    const steps = [
      "$ErrorActionPreference = 'Stop'",
      "Get-Acl -LiteralPath $jeton",
      'throw "Dossier d’un `"autre`" compte"',
      `SetSecurityDescriptorSddlForm('${WINDOWS_PRIVATE_DIR_SDDL}')`,
      '[guid]::NewGuid()',
      'if (Test-Path -LiteralPath $neuf) { throw',
      'CreateDirectory($neuf, $droits)',
      "Copy-Item -LiteralPath '.\\rmm-agent.exe' -Destination $exe",
      `(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne '${SHA}'`,
      '$global:LASTEXITCODE = 1',
      `& $exe install --server-url 'wss://agents.exemple.fr/agent' --pin '${PIN}' --enrollment-token-file 'C:\\Program Files\\rmm-enrollment\\token'`,
      `if ($LASTEXITCODE -ne 0) { throw ("Échec, code" + ' ' + $LASTEXITCODE) }`,
      'finally { Remove-Item -LiteralPath $jeton',
    ]
    const positions = steps.map((step) => command.indexOf(step))
    expect(positions).not.toContain(-1)
    expect(positions).toEqual([...positions].sort((a, b) => a - b))
    // Jamais le binaire du dossier courant, qu'un autre compte pourrait remplacer après le contrôle.
    expect(command).not.toMatch(/[&;{] *\.\\rmm-agent\.exe/)
    expect(command).not.toMatch(/Read-Host|\n/)
  })

  it('catalogue vide : pas de contrôle d’empreinte ; Linux, enrôlement seul', () => {
    expect(build('windows-x64', null)).not.toContain('Get-FileHash')
    expect(build('macos-arm64', null)).not.toContain('shasum')
    expect(build('rhel-x86_64', null)).toBe(`sudo rmm-agent install --server-url 'wss://agents.exemple.fr/agent' --pin '${PIN}' --enrollment-token-file '/etc/rmm-enrollment.token'; sudo rm -f '/etc/rmm-enrollment.token'`)
  })

  it('null sans URL ou empreinte, ou avec un fichier publié douteux ; une seule ligne', () => {
    const file = { file_name: 'rmm-agent.exe', sha256: SHA }
    expect(buildScriptedInstallCommand({ ...info, agent_url: null }, target('windows-x64'), file, MESSAGES)).toBeNull()
    expect(buildScriptedInstallCommand({ ...info, server_cert_fingerprint: null }, target('debian-amd64'), null, MESSAGES)).toBeNull()
    expect(build('windows-x64', { file_name: 'a b.exe', sha256: SHA })).toBeNull()
    expect(build('macos-arm64', { file_name: '; rm -rf', sha256: SHA })).toBeNull()
    expect(build('windows-x64', { file_name: 'rmm-agent.exe', sha256: 'abcd' })).toBeNull()
    for (const t of INSTALL_TARGETS) expect(build(t.key, { file_name: FILES[t.kind]!, sha256: SHA })).not.toContain('\n')
  })

  // Les commandes Unix sont réellement exécutées : `sudo`, le gestionnaire de paquets et les outils de macOS
  // sont remplacés par des doublures, le fichier de jeton de /etc par un fichier du dossier d'essai.
  describe.each([
    ['debian-amd64', 'sh'],
    ['debian-amd64', 'bash'],
    ['rhel-x86_64', 'sh'],
    ['macos-arm64', 'sh'],
    ['macos-arm64', 'bash'],
  ])('%s exécutée par %s', (key, shell) => {
    const t = target(key)
    const name = FILES[t.kind]!
    let dir: string
    let sha256: string
    beforeEach(() => {
      dir = mkdtempSync(join(tmpdir(), 'rmm-scripted-'))
      const tool = (file: string, body: string) => writeFileSync(join(dir, 'bin', file), `#!/bin/sh\n${body}\n`, { mode: 0o755 })
      mkdirSync(join(dir, 'bin'))
      // L'agent note le chemin lancé, le mode de son dossier, ses arguments et le jeton lu (dernier argument).
      const agent = `{ echo "$0"; stat -c %a "$(dirname "$0")"; echo "$@"; for a; do :; done; cat "$a"; } > "$LOG"; exit "\${CODE:-0}"`
      tool('sudo', 'exec "$@"')
      tool('rmm-agent', agent)
      for (const manager of ['apt-get', 'dnf']) tool(manager, 'for a; do :; done; echo "$a" > "$LOG.paquet"; stat -c %a "$(dirname "$a")" >> "$LOG.paquet"')
      tool('shasum', 'exec sha256sum')
      tool('xattr', 'exit 1')
      const file = `#!/bin/sh\n${agent}\n`
      sha256 = createHash('sha256').update(file).digest('hex')
      writeFileSync(join(dir, name), file)
      writeFileSync(join(dir, 'jeton'), 'rmm_enr_essai', { mode: 0o600 })
    })
    afterEach(() => rmSync(dir, { recursive: true, force: true }))

    const run = (code = '0') => {
      const command = build(key, { file_name: name, sha256 })!.replaceAll('/etc/rmm-enrollment.token', join(dir, 'jeton'))
      // Entrée standard fermée : sur le socket que donne Node, bash se croit lancé par rshd et lit ~/.bashrc.
      return spawnSync(shell, ['-c', command], { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], env: { PATH: `${join(dir, 'bin')}:${process.env.PATH}`, LOG: join(dir, 'log'), CODE: code } })
    }
    const lines = (file: string) => readFileSync(join(dir, file), 'utf8').split('\n')

    it('installe depuis un dossier neuf en 0700, puis supprime le jeton et le dossier', () => {
      const result = run()
      expect(result.stderr).toBe('')
      expect(result.status).toBe(0)
      const [path, mode] = lines(t.os === 'macos' ? 'log' : 'log.paquet')
      expect(path).toMatch(new RegExp(`^/tmp/rmm-install\\.[A-Za-z0-9]{10}/${name.replaceAll('.', '\\.')}$`))
      expect(mode).toBe('700')
      expect(lines('log')[2]).toContain(`install --server-url wss://agents.exemple.fr/agent --pin ${PIN} --enrollment-token-file`)
      expect(lines('log')[3]).toBe('rmm_enr_essai')
      expect(existsSync(path!)).toBe(false)
      expect(existsSync(join(dir, 'jeton'))).toBe(false)
    })

    it('fichier remplacé : refus avant toute exécution, jeton supprimé', () => {
      writeFileSync(join(dir, name), '#!/bin/sh\necho pirate > "$LOG"\n')
      const result = run()
      expect(result.status).toBe(1)
      expect(result.stderr).toContain(MESSAGES.hashMismatch)
      expect(existsSync(join(dir, 'log'))).toBe(false)
      expect(existsSync(join(dir, 'log.paquet'))).toBe(false)
      expect(existsSync(join(dir, 'jeton'))).toBe(false)
    })

    it('échec de l’agent : code de retour rendu, jeton supprimé', () => {
      expect(run('3').status).toBe(3)
      expect(existsSync(join(dir, 'jeton'))).toBe(false)
    })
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
