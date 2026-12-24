// Self-hosting documentation, in English (issue #211): mirror of docs-fr.mjs, same commands (docs-commun.mjs),
// same download configuration (telechargements.mjs). The repository guides linked for reference are in French.
// What version VERSION_SANS_NOUVEAUTES did not have yet (free host names, import command shown by the
// console) carries the APRES_VERSION mention (“since v0.17.0”).
import { cards, prose, table } from './composants.mjs'
import {
  AMORCAGE_YAML_EN, ajouterSuites, ANSIBLE_DEBIAN_EN, APRES_VERSION, c, CMD_AMORCAGE, CMD_CHECK, CMD_CLONE_OUTILS, CMD_DEFENDER, CMD_DEMARRAGE, CMD_DEPOT, CMD_DOSSIER_AMORCAGE,
  CMD_EMPREINTE, CMD_ENV, CMD_FICHIER_JETON_UNIX, CMD_FICHIER_JETON_WINDOWS, CMD_FICHIER_JETON_WINDOWS_PARTAGE, CMD_IMPORT_AGENTS, CMD_INSTALL, CMD_INSTALL_TELECHARGER, CMD_JETON, CMD_JETON_API, CMD_LINUX_INSTALL, CMD_LISTE_IP, CMD_LISTE_IP_INSTANCE, CMD_MACOS_INSTALL, CMD_MAJ,
  CMD_MAJ_AVEC_SAUVEGARDE, CMD_MAJ_SANS_SAUVEGARDE, CMD_MAJ_SCRIPT,
  CMD_RESTAURER, CMD_SAUVEGARDE_CLES, CMD_SAUVEGARDER, CMD_VERIFIER, CMD_VERIFIER_SAUVEGARDE, CMD_WINDOWS, construire,
  CRON_SAUVEGARDE, ENV_IMAGES, pre, releaseLien, SCRIPT_MDM_MACOS, SCRIPT_WINDOWS_EN, tableauTelechargements
} from './docs-commun.mjs'
import { TAG, V_AGENTS, V_SERVEUR, VERSION_SANS_NOUVEAUTES } from './telechargements.mjs'
import { LIENS } from './textes.mjs'

const a = (href, text) => `<a href="${href}">${text}</a>`
const ext = (href, text) => `<a href="${href}" rel="noopener">${text}</a>`
const depot = (chemin, texte) => ext(`${LIENS.code}/blob/main/${chemin}`, `${texte} (in French)`)
const tel = tableauTelechargements('en', V_AGENTS)
const TABLE_DOWNLOADS = table(tel.tete, tel.lignes, tel.legende)
const jeton = 'Enrollment token: '
const empreinte = (cmd) => cmd.replace('EMPREINTE', 'FINGERPRINT')
const APRES = APRES_VERSION.en
const VA = `v${VERSION_SANS_NOUVEAUTES}`

const NOTE_REFERENCE = `<p>This page follows the procedure for version ${V_SERVEUR}. The exhaustive reference (variables, edge cases, incident recovery) is in the ${depot('docs/exploitation/installation.md', 'installation guide of the repository')}.</p>`

const P = {
  doc: '/en/docs/',
  prerequis: '/en/docs/requirements/',
  installation: '/en/docs/installation/',
  admin: '/en/docs/first-administrator/',
  appareil: '/en/docs/add-a-device/',
  windows: '/en/docs/add-a-device/windows/',
  linux: '/en/docs/add-a-device/linux/',
  macos: '/en/docs/add-a-device/macos/',
  android: '/en/docs/add-a-device/android/',
  masse: '/en/docs/bulk-deployment/',
  maj: '/en/docs/updates/',
  sauvegarde: '/en/docs/backup-restore/',
  depannage: '/en/docs/troubleshooting/'
}

const GET_TOKEN_FINGERPRINT = (os) => ({
  t: 'Prepare the agent address, the fingerprint and a token',
  h: prose(`<p>Enrolling a ${os} device takes three things: the agents address (here ${c('wss://agents.example.com/agent')}), the fingerprint of the server certificate and an enrollment token. The fingerprint comes from the server:</p>`) +
    pre(`cd /opt/rmm/deploy/compose\n${CMD_EMPREINTE}`) +
    prose(`<p>Create the token in the console (${c('Devices')} › ${c('Add a device')}, shown only once) or on the command line, as ${a(P.admin + '#etape-5', 'on the previous page')}.</p>`)
})

export const DOCS_EN = {
  doc: {
    path: '/en/docs/',
    crumb: 'Documentation',
    title: 'PALMI self-hosting documentation: install step by step',
    description: 'Install PALMI on your own server with Docker Compose: requirements, installation, first administrator, Windows, Linux, macOS and Android agents, updates and backups.',
    kick: 'Documentation',
    h1: 'Install PALMI on your server, step by step.',
    lede: `This documentation goes from a blank Linux server to an enrolled fleet: requirements, Docker Compose installation, first administrator, agents, bulk deployment, updates and backups. It describes version ${V_SERVEUR}, with no third-party account.`,
    resume: 'From a blank server to an enrolled fleet: requirements, installation, agents, updates, backups.',
    ctas: [{ href: P.prerequis, text: 'Start with the requirements', primary: true }, { href: LIENS.docs, text: 'Repository documentation (French)' }],
    body: construire([
      {
        kick: 'The path',
        title: 'What are the steps to self-host PALMI?',
        html: cards([
          { icon: 'i-dns', title: '1. Requirements', text: 'Linux server, Docker, two DNS names, ports 80 and 443, IPv6.', href: P.prerequis },
          { icon: 'i-rocket-launch', title: '2. Installation', text: 'One command with install.sh, or by hand with Docker Compose.', href: P.installation },
          { icon: 'i-vpn-key', title: '3. First administrator', text: 'Create the administrator, organizations, groups and enrollment tokens.', href: P.admin },
          { icon: 'i-computer', title: '4. Add a device', text: 'Install the agent on Windows, Linux, macOS or Android.', href: P.appareil },
          { icon: 'i-rocket-launch', title: '5. Bulk deployment', text: 'Push the agent to a fleet: GPO, Intune, Ansible, macOS MDM.', href: P.masse },
          { icon: 'i-sync', title: '6. Updates', text: 'Upgrade the instance, then the agents by campaign.', href: P.maj },
          { icon: 'i-history', title: '7. Backup and restore', text: 'Encrypted, signed backups and restore on a blank server.', href: P.sauvegarde },
          { icon: 'i-policy', title: '8. Troubleshooting', text: 'Real errors: certificate, fingerprint, IP list, offline agent.', href: P.depannage }
        ], 'en')
      },
      {
        title: `Where do I download the ${V_AGENTS} agents?`,
        id: 'telechargements',
        intro: 'The server images are public; the agents are published as public releases, readable without an account.',
        html: TABLE_DOWNLOADS + prose(`<p>Every release contains a ${c('SHA256SUMS')} file: check the fingerprint of what you download. An agent works with a server of the same or a newer version. The ${c('rmm-server')}, ${c('rmm-console')} and ${c('rmm-caddy')} images are pulled from the public registry at tag ${c(TAG)} (see ${a(P.installation, 'Installation')}).</p>`)
      },
      {
        title: 'Where to go from here?',
        html: prose(`<p>These pages guide the installation. The public repository keeps the full reference: ${depot('docs/exploitation/installation.md', 'installation and operations')}, ${depot('docs/exploitation/sauvegarde.md', 'backup and restore')}, ${depot('docs/exploitation/binaires-agent.md', 'agent binaries')} and ${ext(LIENS.docs, 'all the documentation')}. PALMI is open-source software under AGPL-3.0: if you would rather not run a server, see the ${a('/en/hosting/', 'hosted offer')}. The open-source edition is free and unlimited; see the ${a('/en/pricing/', 'Pricing')} page.</p>`)
      }
    ])
  },

  'doc-prerequis': {
    path: '/en/docs/requirements/',
    crumb: 'Requirements',
    title: 'PALMI self-hosting requirements: server, Docker, DNS, ports',
    description: 'What you need before installing PALMI: a Linux server, Docker Engine 27, two DNS names, ports 80 and 443, IPv6 and outbound access for certificates.',
    kick: 'Documentation · Step 1',
    h1: 'Requirements: what you need before installing.',
    lede: 'PALMI installs on a Linux amd64 server (2 vCPU and 4 GB of memory for about a hundred agents) with Docker Engine 27 or newer and Docker Compose v2. You need two DNS names, inbound ports 80 and 443 and outbound HTTPS access.',
    resume: 'Linux server, Docker, two DNS names, ports 80 and 443, IPv6.',
    body: construire([
      {
        title: 'What does the server need?',
        html: table(['Item', 'Requirement'], [
          ['Server', 'Linux, amd64 or arm64; 2 vCPU and 4 GB of memory for about a hundred agents. The public images are linux/amd64 only: on arm64, build the images on the host (docker compose build, 10 to 30 minutes).'],
          ['Software', `Docker Engine 27 or newer with the Compose v2 plugin, ${c('openssl')}, ${c('git')} and ${c('curl')}. On Debian and Ubuntu the distribution ${c('docker.io')} package is too old: install ${c('docker-ce')} and ${c('docker-compose-plugin')} from Docker's apt repository.`],
          ['Account', `A non-root operations account in the ${c('docker')} group (${c('sudo usermod -aG docker ACCOUNT')}, effective at the next session).`],
          ['Ports', 'TCP 80 and 443 open inbound (443: console and agents; 80: ACME challenge and redirect to HTTPS). Nothing else is published.'],
          ['Outbound access', 'HTTPS to Let’s Encrypt or ZeroSSL for the console certificates, no account needed.'],
          ['Email', 'An SMTP relay, optional: invitations and password resets.'],
          ['Database', 'PostgreSQL 17, provided by the Docker Compose stack (dedicated database). Do not point PALMI at a database already used by other software.']
        ], 'Server requirements')
      },
      {
        title: 'Which DNS names do I create?',
        id: 'dns',
        intro: 'Two names pointing to the public address of the server: one for the console, one for the agents.',
        html: pre(`console.example.com.   A      203.0.113.10
console.example.com.   AAAA   2001:db8::10
agents.example.com.    A      203.0.113.10
agents.example.com.    AAAA   2001:db8::10`) + prose(`<p>In the ${c('.env')} file, ${c('RMM_DOMAIN=example.com')} gives these two names. The certificate for ${c('console.example.com')} is obtained automatically (ACME). ${c('agents.example.com')} has no public certificate: the PALMI server presents its own, which agents pin by fingerprint. Create AAAA records only if the server has a public IPv6 address.</p>`) +
          prose(`<p><strong>Free host names</strong>, ${APRES}: if your names are not ${c('console.')} and ${c('agents.')} followed by the domain (for example ${c('rmm.example.com')} and ${c('rmm-agents.example.com')}), set them with ${c('RMM_CONSOLE_HOST')} and ${c('RMM_AGENTS_HOST')} in ${c('.env')}, or with the ${c('--console-host')} and ${c('--agents-host')} options of the install script. The two names must differ: Caddy routes on the requested name. Every public address derives from them (console, token issuer, agents address, agents certificate). In ${VA}, only ${c('console.DOMAIN')} and ${c('agents.DOMAIN')} are possible, and the script refuses the options instead of ignoring them.</p>`)
      },
      {
        title: 'What should I know about IPv6?',
        id: 'ipv6',
        html: prose(`<p>The stack is dual-stack (IPv4 and IPv6). For IPv6 clients to keep their real address (IP list, logs, audit), Docker must handle IPv6 through ${c('ip6tables')}, enabled by default since Docker Engine 27. For a manual installation on Docker Engine 25 or 26 (the install script requires version 27), set ${c('"ip6tables": true')} with ${c('"experimental": true')} in ${c('/etc/docker/daemon.json')}, or publish on IPv4 only: do not create an AAAA record and set in ${c('.env')}:</p>`) +
          pre('RMM_HTTP_PORT=0.0.0.0:80\nRMM_HTTPS_PORT=0.0.0.0:443') +
          prose(`<p>On a host where the dual-stack network cannot be created (IPv6 disabled in the kernel), the ${c('docker-compose.ipv4.yml')} override switches everything to IPv4: ${c('COMPOSE_FILE=docker-compose.yml:docker-compose.ipv4.yml')} in ${c('.env')}. Details: ${depot('docs/exploitation/installation.md', 'repository guide, section 3.1')}.</p>`)
      }
    ])
  },

  'doc-installation': {
    path: '/en/docs/installation/',
    crumb: 'Installation',
    title: `Install PALMI with one command using Docker (public images ${TAG})`,
    description: `Install PALMI on a Linux server with the install.sh script from the public ${TAG} images: requirements, domain, first administrator and a health check.`,
    kick: 'Documentation · Step 2',
    h1: 'Install PALMI with one command.',
    lede: `The install.sh script pulls the public ${TAG} images of PALMI, starts PostgreSQL, the server, the console and the Caddy proxy, then creates the first administrator. Four command-line steps, no graphical interface and no secret passed as an argument.`,
    resume: 'Download install.sh, run it with your domain, note the fingerprint, check the health.',
    ctas: [{ href: LIENS.code, text: 'View the source code on GitHub', primary: true, icon: 'i-github' }, { href: '/en/docs/requirements/', text: 'Requirements' }],
    body: construire([
      {
        title: 'Before you deploy',
        id: 'before-you-deploy',
        html: prose(`<p>Before any deployment, assess the risks associated with PALMI’s administration privileges. Limit access to the console and to authorised accounts, protect credentials, plan for backups and test their restoration. Consult the ${ext(LIENS.securite, 'security policy')} for the supported versions and for alerts; test updates in your own environment before applying them, according to your procedures.</p>`)
      },
      {
        title: 'How do I install the stack?',
        id: 'procedure',
        intro: 'On a new Linux amd64 server (Debian or Ubuntu), once the requirements are met: two DNS names already point to the server.',
        steps: [
          {
            t: 'Download and read the script',
            h: prose(`<p>The ${c('install.sh')} script is in the public repository. Read it before running it with root rights.</p>`) + pre(CMD_INSTALL_TELECHARGER('en'))
          },
          {
            t: 'Run the installation',
            h: pre(CMD_INSTALL) + prose(`<p>The script checks the requirements (Docker version, architecture, free ports 80 and 443, DNS of both names as a simple warning), fetches the deployment files at the tag of the latest version into ${c('/opt/rmm')}, writes ${c('.env')} at 0600 (generated secrets, never printed, three public images at the chosen tag), pulls the images and starts the stack without building anything. It then creates the first administrator, the internal organization and an enrollment token through the bootstrap CLI. The administrator password is typed twice without echo at the terminal: never as an argument. By default, the script installs the latest published version. Host names other than ${c('console.')} and ${c('agents.')} followed by the domain are given with ${c('--console-host')} and ${c('--agents-host')}, ${APRES} (see ${a(P.prerequis + '#dns', 'requirements')}).</p>`)
          },
          {
            t: 'Note the address and the fingerprint',
            h: prose(`<p>At the end, the script prints the console address, the agent plane address and the <strong>fingerprint to pin</strong> (${c('--pin')}): write it down, it is the ${c('--pin')} value of every agent. Sign in to the console with the administrator address and password. The enrollment token of the internal organization is in ${c('/opt/rmm/deploy/compose/amorcage/')} (file ${c('jeton-interne-postes')}, group “Postes”, valid 7 days for 50 devices). Before adding a device from the console, fill its agent catalog: one command ${a(P.maj + '#agents', 'imports the public releases')}.</p>`)
          },
          {
            t: 'Check the health of the installation',
            h: pre(CMD_CHECK) + prose(`<p>${c('check')} verifies the containers, the images in service, the DNS of both names, the console HTTPS (200, redirect or 403 outside the IP list), the agents TCP passthrough, locally then through the public name (the fingerprint seen must be the one to pin), and the expiry of the console certificate. It exits with code 1 if a point fails: the ${a(P.depannage, 'troubleshooting')} page covers the common cases. The script is also in the instance repository ${APRES}: ${c('sudo sh /opt/rmm/deploy/install.sh check')} works from any folder. An instance installed in ${VA} only has the downloaded copy: keep it, it also serves for ${a(P.maj, 'updates')}.</p>`)
          }
        ]
      },
      {
        title: 'Which options does the script accept?',
        id: 'options',
        html: table(['Option', 'Effect'], [
          [c('--domain DOMAIN'), 'instance domain: names console.DOMAIN and agents.DOMAIN'],
          [c('--console-host NAME') + ' ' + c('--agents-host NAME'), `other host names (two different names), for example rmm.example.com and rmm-agents.example.com; ${APRES} only: in ${VA}, the script refuses these options`],
          [c('--admin-email ADDRESS'), 'address of the first administrator; ' + c('--admin-name') + ' and ' + c('--organisation') + ' for their name and the internal organization name'],
          [c('--admin-password-file F'), 'password in a 0600 file; without a terminal or with ' + c('--yes') + ', it is generated in ' + c('amorcage/mot-de-passe-admin') + ' (store it safely, then delete it)'],
          [c('--version X.Y.Z'), 'version to install (default: the latest published tag)'],
          [c('--dir DIR'), 'installation folder (default ' + c('/opt/rmm') + ')'],
          [c('--lang fr|en'), 'language of the messages: English unless the locale (' + c('LC_ALL') + ', ' + c('LANG') + ') starts with ' + c('fr') + '; exit codes are the same'],
          [c('--yes'), 'no questions: for automation'],
          [c('--construire'), 'builds the images on the host instead of pulling the public images, the only way on an arm64 server (10 to 30 minutes)'],
          [c('check'), 'end-to-end health check (exit code 1 if a point fails)'],
          [c('update --version X.Y.Z'), `update, see ${a(P.maj, 'Updates')}; ${c('--sans-sauvegarde')} lifts the recent-backup requirement`]
        ], 'install.sh options') + prose(`<p>The script can be rerun: it only does what is missing, and refuses to silently change a domain or a name already set, as well as a non-empty folder that is not an installation. Exit codes: 0 success, 1 failure, 2 malformed command, 3 missing requirement, 5 refusal. ${c('sh install.sh --help')} lists everything (the script messages are in French).</p>`)
      },
      {
        title: 'Can I install by hand?',
        id: 'a-la-main',
        html: prose(`<p>Yes: the script automates these commands, which remain the reference for a special case or a diagnosis. Fetch the repository at the version tag, create the ${c('.env')} file, point to the public images, then start the stack. Do not run ${c('docker compose build')} in this setup: it would rebuild the images locally under the names of the public images.</p>`) +
          pre(CMD_DEPOT(LIENS.code)) + pre(CMD_ENV) + pre(`RMM_DOMAIN=example.com\n${ENV_IMAGES}`) + pre(CMD_DEMARRAGE) +
          prose(`<p>Leave ${c('RMM_CONSOLE_ALLOWED_CIDRS')} empty until you have checked your public address (IP list, see ${a(P.depannage, 'troubleshooting')}); fill in the ${c('SMTP_*')} variables to send emails; ${c('RMM_CONSOLE_HOST')} and ${c('RMM_AGENTS_HOST')} for other host names, ${APRES}. Secrets live only in ${c('.env')}. The first administrator is then created as in the ${a(P.admin, 'next step')}. Checks:</p>`) + pre(CMD_VERIFIER) +
          prose(`<p>The first command should answer ${c('200')} (or ${c('403')} outside the IP list), the second ${c('200')}. The third prints the fingerprint of the agents certificate: the ${c('--pin')} value.</p>`)
      },
      {
        title: 'Which services run afterwards?',
        html: table(['Service', 'Role'], [
          [c('db'), 'PostgreSQL 17, database data volume'],
          [c('rmm-server'), 'agent listener (server TLS, pinned) and console API listener; volumes for the cryptographic material and the package repository'],
          [c('console-migrate'), 'console table migration, once before the console, then exits'],
          [c('console'), 'the web console'],
          [c('caddy'), 'reverse proxy: only 80 and 443 published, ACME certificate for the console, TCP passthrough for agents'],
          [c('console-admin'), 'bootstrap and administration CLI, run on demand with docker compose run']
        ], 'Stack services') + prose(NOTE_REFERENCE)
      }
    ])
  },

  'doc-admin': {
    path: '/en/docs/first-administrator/',
    crumb: 'First administrator',
    title: 'Create the first PALMI administrator, organizations and tokens',
    description: 'Create the first administrator, the internal organization, customer organizations, groups and enrollment tokens with the console-admin bootstrap command.',
    kick: 'Documentation · Step 3',
    h1: 'Create the administrator, organizations and tokens.',
    lede: 'A new instance has no account and no open sign-up. One command, console-admin bootstrap, creates the first administrator, the internal organization, the customer organizations, their groups and the enrollment tokens.',
    resume: 'The console-admin bootstrap command, idempotent, no password as an argument.',
    body: construire([
      {
        title: 'How do I create the first administrator?',
        id: 'procedure',
        intro: 'The command reads a declarative file, creates only what is missing and can be rerun at will. If you installed with install.sh, the first administrator, the internal organization and a token already exist: use this page for client organizations and later tokens.',
        steps: [
          {
            t: 'Check that the server is ready',
            h: pre('cd /opt/rmm/deploy/compose\ndocker compose exec caddy wget -qO- http://rmm-server:8080/readyz') + prose('<p>The command should answer. Otherwise bootstrap stops without writing anything (“schema rmm missing or incomplete”): wait for the rmm-server migrations to finish.</p>')
          },
          {
            t: 'Prepare the folder and the bootstrap file',
            h: prose(`<p>The ${c('amorcage')} folder is mounted into the container. Create it before any ${c('console-admin')} command, otherwise Docker refuses to start the container.</p>`) + pre(CMD_DOSSIER_AMORCAGE) +
              prose(`<p>Minimal example, to adapt (${c('slug')}: lowercase letters, digits and hyphens). The file contains no password, only its source:</p>`) + pre(AMORCAGE_YAML_EN) +
              prose(`<p>Password sources: ${c('from: stdin')} (one per run), ${c('from: file')} with ${c('path')} (existing 0600 file) or ${c('from: generate')} with ${c('path')} (32 characters written to a new 0600 file). At least 12 characters.</p>`)
          },
          {
            t: 'Run the bootstrap',
            h: pre(CMD_AMORCAGE) + prose(`<p>${c('read -rs')} reads the password without echoing it, ${c('printf')} passes it on standard input (never as an argument), ${c('--user')} runs the CLI under your account so it writes its files as you. The CLI output is in French. First run: one ${c('créé')} (created) line per item and a final summary. Rerun, it prints ${c('existait')} (already existed) everywhere. Exit code 0 if everything is in place, 1 if a step failed (rerunning resumes where it stopped), 2 for a malformed command.</p>`)
          },
          {
            t: 'Sign in and enable two-factor authentication',
            h: prose(`<p>Open ${c('https://console.example.com')}, sign in with the administrator email and password, then enable two-factor authentication (Settings › Security). Add the next members by invitation from the console (SMTP required) or with ${c('org add-member')}. Delete the generated password files once handed over: the ${c('amorcage')} folder is not backed up.</p>`)
          },
          {
            t: 'Get or create an enrollment token',
            h: prose(`<p>Tokens requested in the file are written to ${c('amorcage/jeton-…')} (the database keeps only their fingerprint: a lost token cannot be read back). To create another, for example for 50 devices over 7 days:</p>`) +
              pre(CMD_JETON('dupont-firm', 'Workstations', 'Paris branch rollout', 'paris-branch-token', 50)) +
              prose(`<p>Without ${c('--output')}, the token is printed once on standard output. Validity from 1 to 30 days, 1 to 10,000 uses (one use per device). Revocation: ${c('enrollment revoke --org dupont-firm --id IDENTIFIER')}.</p>`)
          }
        ]
      },
      {
        title: 'Which console-admin commands are available?',
        id: 'commandes',
        html: table(['Command', 'Effect'], [
          [c('admin create --email … --name … --generate-password /amorcage/mdp-name'), 'another instance administrator'],
          [c('org create --slug … --name … --owner …'), 'an organization (the owner is an existing account)'],
          [c('org list'), 'the instance organizations'],
          [c('org add-member --org … --email … --role technician'), 'adds a member: owner, admin, technician or viewer'],
          [c('group create --org … --name … --consent prompt|notify|none'), 'a device group and its consent mode for remote control'],
          [c('enrollment create|list|revoke --org …'), 'create, list or revoke enrollment tokens'],
          [c('ip-allowlist list|add|remove|clear --org …'), 'IP list of an organization']
        ], 'console-admin commands') + prose(`<p>Prefix: ${c('docker compose run --rm --user "$(id -u):$(id -g)" console-admin')}. Add ${c('-T')} when a secret arrives on standard input. ${c('console-admin --help')} lists everything.</p>`)
      }
    ])
  },

  'doc-appareil': {
    path: '/en/docs/add-a-device/',
    crumb: 'Add a device',
    title: 'Add a device to PALMI: Windows, Linux, macOS, Android',
    description: 'Install the PALMI agent on Windows, Linux (deb, rpm), macOS or Android: what to prepare (address, fingerprint, token) and where to download the agent.',
    kick: 'Documentation · Step 4',
    h1: 'Add a device to your fleet.',
    lede: 'Installing the PALMI agent takes three things: the agents address, the fingerprint of the server certificate and an enrollment token. Once enrolled, the device appears in the console, in the token group. Choose the system.',
    resume: 'Address, fingerprint and token, then the Windows, Linux, macOS or Android agent.',
    body: construire([
      {
        title: 'Which system do I install?',
        html: cards([
          { icon: 'i-computer', title: 'Windows', text: 'Windows 10 and 11, Windows Server (x64), Windows 11 ARM64: SYSTEM service.', href: P.windows },
          { icon: 'i-terminal', title: 'Linux', text: '.deb packages (Debian, Ubuntu) and .rpm (Rocky, AlmaLinux, Fedora), x86_64 and aarch64.', href: P.linux },
          { icon: 'i-computer', title: 'macOS', text: 'Apple Silicon and Intel: universal binary, launchd daemon, permissions to grant.', href: P.macos },
          { icon: 'i-screen-share', title: 'Android', text: 'myIT Agent app for attended assistance, enrolled by QR code.', href: P.android }
        ], 'en', { two: true })
      },
      {
        title: 'What should I prepare before installing an agent?',
        id: 'preparer',
        html: table(['Item', 'Where to find it'], [
          ['Agents address', `${c('wss://agents.example.com/agent')}: ${c('agents.')} followed by your domain, or the name set by ${c('RMM_AGENTS_HOST')} (${APRES}). Printed by the install script and shown by the console (API ${c('GET /api/v1/enrollment/install-info')}).`],
          ['Certificate fingerprint', `On the server: ${c(CMD_EMPREINTE)} (lowercase hexadecimal). It is the ${c('--pin')} value.`],
          ['Enrollment token', `Console: ${c('Devices')} › ${c('Add a device')} (shown only once); or ${c('console-admin enrollment create')}, see ${a(P.admin, 'step 3')}. One use per device.`],
          ['Device network', 'Outbound TCP 443 to the agents address. The agent opens no listening port.'],
          ['Device rights', 'Administrator (Windows), sudo (Linux and macOS).']
        ], 'To prepare')
      },
      {
        title: 'Where do I download the agents?',
        id: 'telechargements',
        intro: `Public releases of the ${V_AGENTS} agents, readable without an account.`,
        html: TABLE_DOWNLOADS + prose(`<p>The console ${c('Add a device')} window also offers the download, on one condition: the instance catalog must contain the agent for that system. On a new instance it is empty, and the instance administrator imports it with one command from the public releases (see ${a(P.maj + '#agents', 'updates')}); ${APRES}, the console shows that command while the catalog is empty. Otherwise, download from the release and install with the commands of the pages above. The token is never written as a command argument: it is read from the keyboard or from a file.</p>`)
      }
    ])
  },

  'doc-windows': {
    path: '/en/docs/add-a-device/windows/',
    crumb: 'Windows',
    title: 'Install the PALMI agent on Windows (10, 11, Server)',
    description: 'Install the PALMI agent on Windows 10, 11 or Server: download rmm-agent.exe, check its SHA-256 fingerprint and run rmm-agent.exe install in PowerShell.',
    kick: 'Documentation · Add a device',
    h1: 'Install the agent on Windows.',
    lede: 'The Windows agent is a single file, rmm-agent.exe, that copies itself to C:\\Program Files\\rmm and registers as an automatic-start Windows service. Installation runs in an elevated PowerShell, with the token read from the keyboard.',
    resume: 'rmm-agent.exe install in an elevated PowerShell, token read from the keyboard.',
    body: construire([
      {
        title: 'How do I install the agent on a Windows device?',
        id: 'procedure',
        intro: 'Windows 10 and 11 or Windows Server on x64; Windows 11 on ARM64. An administrator account on the device.',
        steps: [
          GET_TOKEN_FINGERPRINT('Windows'),
          {
            t: 'Download the agent and check its fingerprint',
            h: prose(`<p>Download ${c('rmm-agent.exe')} and ${c('SHA256SUMS')} from the ${releaseLien('windows-x64', `Windows x64 ${V_AGENTS}`)} or ${releaseLien('windows-arm64', `Windows ARM64 ${V_AGENTS}`)} release. In PowerShell, in the file folder, the result must match the ${c('rmm-agent.exe')} line of ${c('SHA256SUMS')}:</p>`) +
              pre('(Get-FileHash .\\rmm-agent.exe -Algorithm SHA256).Hash.ToLower()\nSelect-String rmm-agent.exe .\\SHA256SUMS') +
              prose('<p>If it differs, do not install this file.</p>')
          },
          {
            t: 'Install in an elevated PowerShell',
            h: prose(`<p>Open PowerShell as administrator, go to the file folder, replace ${c('FINGERPRINT')} and the address with yours, then paste the token when prompted:</p>`) + pre(empreinte(CMD_WINDOWS(jeton)))
          },
          {
            t: 'Check',
            h: pre('Get-Service rmm-agent\nGet-Content C:\\ProgramData\\rmm\\logs\\agent.log -Tail 50') + prose(`<p>The device appears in ${c('Devices')} within a few seconds, in the token group.</p>`)
          }
        ]
      },
      {
        title: 'Windows or the antivirus flags the file: what now?',
        id: 'avertissement',
        html: prose(`<p>A file downloaded by a browser carries the Internet origin mark (Mark-of-the-Web): SmartScreen may show a warning. After checking the fingerprint (step 2), you can clear the mark with ${c('Unblock-File -Path .\\rmm-agent.exe')}. A remote-control agent is flagged by heuristic engines; set your antivirus exclusions before installing. For Microsoft Defender, in an elevated PowerShell:</p>`) + pre(CMD_DEFENDER) + prose(`<p>On a managed fleet, set these exclusions through GPO or Intune. Uninstall: ${c('& \'C:\\Program Files\\rmm\\rmm-agent.exe\' uninstall')} (add ${c('--purge')} to erase the device identity too).</p>`)
      }
    ])
  },

  'doc-linux': {
    path: '/en/docs/add-a-device/linux/',
    crumb: 'Linux',
    title: 'Install the PALMI agent on Linux (deb and rpm packages)',
    description: 'Install the PALMI agent on Debian, Ubuntu, Rocky, AlmaLinux or Fedora: download the deb or rpm package, check the SHA-256 and run rmm-agent install.',
    kick: 'Documentation · Add a device',
    h1: 'Install the agent on Linux.',
    lede: 'The Linux agent is a .deb (Debian, Ubuntu) or .rpm (Rocky Linux, AlmaLinux, Fedora) package, for x86_64 and aarch64, with systemd. The package ships the binary and the systemd unit; rmm-agent install records the server and the token, then starts the service.',
    resume: '.deb or .rpm package, then sudo rmm-agent install with the token on standard input.',
    body: construire([
      {
        title: 'Which distributions are supported?',
        html: table(['Distribution', 'Versions', 'Package'], [
          ['Debian', '12 and 13', '.deb'],
          ['Ubuntu LTS', '24.04 and 26.04', '.deb'],
          ['Rocky Linux, AlmaLinux', '9', '.rpm'],
          ['Fedora', '44 and 45', '.rpm']
        ], 'Supported Linux distributions') + prose('<p>On x86_64 (amd64) and aarch64 (arm64), with systemd. Elsewhere the agent may start but nothing is tested or guaranteed.</p>')
      },
      {
        title: 'How do I install the agent on a Linux device?',
        id: 'procedure',
        steps: [
          GET_TOKEN_FINGERPRINT('Linux'),
          {
            t: 'Download the package and check its fingerprint',
            h: prose(`<p>From the ${releaseLien('linux-paquets', `Linux ${V_AGENTS}`)} release, download only the package for your architecture, plus ${c('SHA256SUMS')}, then in the same folder:</p>`) + pre('sha256sum --ignore-missing -c SHA256SUMS')
          },
          {
            t: 'Install the package',
            h: pre('# Debian, Ubuntu\nsudo apt-get install -y ./rmm-agent_*.deb\n# Rocky, AlmaLinux, Fedora\nsudo dnf install -y ./rmm-agent-*.rpm') +
              prose(`<p>The package installs ${c('/usr/bin/rmm-agent')} and the ${c('rmm-agent.service')} unit without enabling it: the server, the fingerprint and the token are still missing.</p>`)
          },
          {
            t: 'Enroll the device',
            h: prose(`<p>Replace ${c('FINGERPRINT')} and the address. The token is read without echo, then passed on standard input:</p>`) + pre(empreinte(CMD_LINUX_INSTALL(jeton))) +
              prose(`<p>${c('install')} writes ${c('/etc/rmm-agent/agent.toml')} (0600, root), then enables and starts the service. On first start the agent generates its key on the device.</p>`)
          },
          {
            t: 'Check',
            h: pre('systemctl status rmm-agent\njournalctl -u rmm-agent -f') + prose(`<p>The device appears in ${c('Devices')} within a few seconds. Uninstall: ${c('sudo rmm-agent uninstall')} (or ${c('sudo apt-get purge rmm-agent')}, ${c('sudo dnf remove rmm-agent')}).</p>`)
          }
        ]
      }
    ])
  },

  'doc-macos': {
    path: '/en/docs/add-a-device/macos/',
    crumb: 'macOS',
    title: 'Install the PALMI agent on macOS (Apple Silicon and Intel)',
    description: 'Install the PALMI agent on a Mac: download the archive, check the SHA-256, run install.sh, then grant full disk access and the remote-control permissions.',
    kick: 'Documentation · Add a device',
    h1: 'Install the agent on macOS.',
    lede: 'The macOS agent is a universal binary for Apple Silicon and Intel, shipped in an archive with its install.sh script. It copies itself into the system, loads as a launchd daemon, then needs macOS permissions that you grant by hand on each Mac.',
    resume: 'Archive and install.sh, launchd daemon, macOS permissions to grant on each Mac.',
    body: construire([
      {
        title: 'How do I install the agent on a Mac?',
        id: 'procedure',
        intro: 'The last two major macOS versions and an administrator account on the Mac.',
        steps: [
          GET_TOKEN_FINGERPRINT('macOS'),
          {
            t: 'Download the archive and check its fingerprint',
            h: prose(`<p>From the ${releaseLien('macos', `macOS ${V_AGENTS}`)} release, download the ${c('.tar.gz')} archive and ${c('SHA256SUMS')}. In Terminal, the result must match the archive line in ${c('SHA256SUMS')}:</p>`) + pre('shasum -a 256 rmm-agent-macos-*.tar.gz\ngrep tar.gz SHA256SUMS')
          },
          {
            t: 'Extract and install',
            h: prose(`<p>${c('install.sh')} removes the quarantine attribute from the verified binary (macOS warns when opening a downloaded file: never disable Gatekeeper), then runs ${c('rmm-agent install')}. Replace ${c('FINGERPRINT')} and the address:</p>`) + pre('tar -xzf rmm-agent-macos-*.tar.gz\ncd rmm-agent-macos-*/') + pre(empreinte(CMD_MACOS_INSTALL(jeton))) +
              prose(`<p>The agent copies itself to ${c('/Library/Application Support/rmm-agent')} and starts as a system service.</p>`)
          },
          {
            t: 'Grant full disk access',
            h: prose(`<p>Without this permission, commands and the terminal launched from the console get “Operation not permitted” on protected folders. In System Settings › Privacy & Security › Full Disk Access, click +, type ⇧⌘G, enter ${c('/Library/Application Support/rmm-agent/bin/rmm-agent')}, add the file and turn the switch on.</p>`)
          },
          {
            t: 'Check',
            h: pre('sudo launchctl print system/fr.aidalinfo.rmm-agent | head -20\ntail -f "/Library/Logs/rmm-agent/agent.log"') + prose(`<p>The Mac appears in ${c('Devices')} within a few seconds.</p>`)
          }
        ]
      },
      {
        title: 'What must be allowed for screen control?',
        html: prose(`<p>“Take control” needs a logged-in session on the Mac and two permissions granted to the file ${c('/Library/Application Support/rmm-agent/bin/rmm-agent')}: Screen & System Audio Recording, then Accessibility. Each attempt from the console reports the missing permission: expect two attempts before the first successful session. Windows event logs and updates are Windows-only.</p>`)
      }
    ])
  },

  'doc-android': {
    path: '/en/docs/add-a-device/android/',
    crumb: 'Android',
    title: 'Install the PALMI agent on Android (APK, QR code)',
    description: 'Install the myIT Agent app on Android 10 or newer: download the APK, install it, scan the enrollment QR code and grant the permissions.',
    kick: 'Documentation · Add a device',
    h1: 'Install the agent on Android.',
    lede: 'The myIT Agent app installs from an APK file, outside the Play Store, on Android 10 or newer. It enrolls by scanning a QR code from the console and is used for attended assistance: the user accepts each remote-control session.',
    resume: 'Universal APK, QR code enrollment, attended assistance.',
    body: construire([
      {
        title: 'How do I install the agent on a phone or tablet?',
        id: 'procedure',
        intro: 'Commands, terminal, file transfer and scripts are not offered on Android.',
        steps: [
          {
            t: 'Download the APK',
            h: prose(`<p>Download the universal APK from the ${releaseLien('android', `Android ${V_AGENTS}`)} release (with ${c('SHA256SUMS')} to check the file), or enable the organization download page in the console (Settings › Security policies), a permanent link to send to the user.</p>`)
          },
          {
            t: 'Install the app',
            h: prose('<p>Open the file on the phone. Android asks to allow installing from this source (“Unknown apps”), then Play Protect may show a warning: “More details” › “Install anyway”. The app is called myIT Agent.</p>')
          },
          {
            t: 'Allow restricted settings',
            h: prose('<p>An app installed from a file cannot enable accessibility until the user allows it: Settings › Apps › myIT Agent › ⋮ menu › “Allow restricted settings”. The app also shows a screen that leads to the right setting.</p>')
          },
          {
            t: 'Create the token and show the QR code',
            h: prose(`<p>In the console: ${c('Devices')} › ${c('Enrollment tokens')} › ${c('Add an Android phone')}. Choose the group, the validity and the number of uses. The enrollment QR code contains the token and is shown only once: do not share it.</p>`)
          },
          {
            t: 'Link the phone',
            h: prose(`<p>In the app, tap Scan the QR code (not the phone camera), frame the QR code, check the link, then tap Link. Without a camera: paste the enrollment link, or use detailed entry (server address ${c('wss://…')}, certificate fingerprint, token).</p>`)
          },
          {
            t: 'Grant the permissions',
            h: prose('<p>The Permissions screen lists what is left to enable: notifications, full-screen requests and, so the technician can touch the screen, the accessibility service. The phone appears in Devices with its inventory (model, Android version, battery, network, storage).</p>')
          }
        ]
      }
    ])
  },

  'doc-masse': {
    path: '/en/docs/bulk-deployment/',
    crumb: 'Bulk deployment',
    title: 'Deploy the PALMI agent in bulk: GPO, Intune, Ansible, macOS MDM',
    description: 'Deploy the PALMI agent across a fleet: multi-use token, GPO or Intune startup script, Ansible playbook for Linux and the limits of macOS MDM deployment.',
    kick: 'Documentation · Bulk deployment',
    h1: 'Deploy the agent across a whole fleet.',
    lede: 'Bulk deployment relies on three agent building blocks: an enrollment token with several uses, the --enrollment-token-file option that reads this token from a file, and an installation run as SYSTEM or root. Here is what that looks like with a GPO, Intune or Ansible.',
    resume: 'Multi-use token, non-interactive install: GPO, Intune, Ansible; limits on macOS.',
    body: construire([
      {
        title: 'How do I deploy the agent to several devices?',
        id: 'procedure',
        intro: 'The recipes below assemble the documented agent commands: try them on a pilot device before rolling out.',
        steps: [
          {
            t: 'Create a token for the batch',
            h: pre(CMD_JETON('dupont-firm', 'Workstations', 'Paris branch rollout', 'paris-branch-token', 50)) + prose(`<p>One use is consumed per enrolled device: set ${c('--max-uses')} to the number of devices in the batch and a short validity (${c('--valid-days')}, 30 days at most). The token is a secret: the database keeps only its fingerprint.</p>`)
          },
          {
            t: 'Host the agent and the token',
            h: prose(`<p>Download the agent from the ${a(P.appareil + '#telechargements', 'public releases')} and check its fingerprint (${c('SHA256SUMS')}), or first fill the instance catalog with the ${a(P.maj + '#agents', 'import of the public releases')}: the ${c('Add a device')} window then offers the download and, ${APRES}, a “Scripted deployment (no prompt)” variant of the command, with the address and fingerprint of your instance. Detailed reference: ${depot('docs/exploitation/deploiement-en-masse.md', 'bulk deployment')}. Put the agent file and the token file where devices read them (share, Intune package, automation server) with read rights limited to the devices concerned: the token must not be readable by everyone.</p>`)
          },
          {
            t: 'Run the installation on each device',
            h: prose(`<p>The command is the one from the per-system pages, with ${c('--enrollment-token-file')} followed by the file path instead of ${c('-')}. It must run as SYSTEM (Windows) or root (Linux, macOS). Never use a folder where any account can create a file (${c('C:\\ProgramData')}, ${c('C:\\Windows\\Temp')}, ${c('/tmp')}): an account on the device could prepare the file in advance and read or replace the token. The commands below create the location with its final rights and refuse one that already exists; delete the token after the installation. On Windows (Windows PowerShell 5.1 as administrator), SYSTEM and administrators only:</p>`) + pre(CMD_FICHIER_JETON_WINDOWS(jeton)) +
              prose('<p>With nobody at the device (Intune, PDQ, SCCM: the script runs as SYSTEM), a keyboard prompt would fail or wait forever. On a domain-joined device, read the token instead from a read-only share limited to the targeted computer accounts and administrators (replace the path):</p>') + pre(CMD_FICHIER_JETON_WINDOWS_PARTAGE('\\\\server\\rmm$\\rmm-token.txt', 'empty token file')) +
              prose('<p>On Linux and macOS, root only:</p>') + pre(CMD_FICHIER_JETON_UNIX(jeton)) +
              prose('<p>The recipes below first check whether the service or its configuration is present: they can be rerun without side effects.</p>')
          },
          {
            t: 'Check, then revoke the token',
            h: pre('CLI="docker compose run --rm --user $(id -u):$(id -g) console-admin"\n$CLI enrollment list --org dupont-firm\n$CLI enrollment revoke --org dupont-firm --id IDENTIFIER --reason "rollout finished"') + prose('<p>Once the batch is enrolled, revoke the token and delete its copies.</p>')
          }
        ]
      },
      {
        title: 'How do I deploy with a GPO on Windows?',
        id: 'gpo',
        html: prose(`<p>A group policy can run a PowerShell script at computer startup, as SYSTEM (Computer Configuration › Policies › Windows Settings › Scripts › Startup). The script below does nothing if the agent is already installed, checks the file fingerprint before running it and reads the token from the share: grant read access on the share to the Domain Computers group only.</p>`) + pre(SCRIPT_WINDOWS_EN) +
          prose(`<p>An agent pushed by script is not subject to the Internet origin mark. Set the antivirus exclusions through the same GPO (see ${a(P.windows + '#avertissement', 'the Windows page')}).</p>`)
      },
      {
        title: 'How do I deploy with Intune?',
        id: 'intune',
        html: prose(`<p>The same script deploys as a platform PowerShell script (system context) or inside a Win32 app, with the file ${c('C:\\Program Files\\rmm\\rmm-agent.exe')} as detection rule. Beware: an Intune script is readable by tenant administrators, and the token should not appear in it in clear text if you can avoid it. Prefer a token file shipped with the app, a short-lived token with limited uses, revoked as soon as the batch is done. For a Win32 app: command ${c('powershell.exe -ExecutionPolicy Bypass -File rmm-install.ps1')}, System install behavior.</p>`)
      },
      {
        title: 'What about PDQ Deploy or SCCM?',
        id: 'pdq-sccm',
        html: prose(`<p>The same script, run as SYSTEM: ${c('rmm-agent.exe install')} with ${c('--server-url')}, ${c('--pin')} and ${c('--enrollment-token-file')}, the token file created by the command above just before and deleted just after, or read from a restricted share and passed on standard input (${c('--enrollment-token-file -')}). Detection rule: the ${c('rmm-agent')} service.</p>`)
      },
      {
        title: 'How do I deploy with Ansible on Linux?',
        id: 'ansible',
        html: prose(`<p>Playbook for Debian or Ubuntu devices: it copies the package, installs it, drops the token readable by root only (kept in an Ansible Vault), enrolls the device (only once thanks to ${c('creates')}) then deletes the file. On Rocky, AlmaLinux or Fedora, replace ${c('ansible.builtin.apt')} with ${c('ansible.builtin.dnf')}, ${c('name:')} set to the package path and ${c('disable_gpg_check: true')}: the Linux package is not signed. The token does not appear in the process list: it is in the file, not on the command line.</p>`) + pre(ANSIBLE_DEBIAN_EN)
      },
      {
        title: 'Can Macs be deployed through MDM?',
        id: 'mdm-macos',
        html: prose(`<p>Yes, by script, without a ${c('.pkg')} package. The macOS agent is signed with an internal certificate, without Developer ID or Apple notarization, and an MDM only installs a ${c('.pkg')} signed with a Developer ID: PALMI ships none. An MDM (Jamf, Mosyle, Kandji…) that can drop a file and run a script as root can, however, install the universal binary of the macOS release, dropped in ${c('/private/var/root')}, with the token in a root 0600 file. The script copies the binary to a new folder restricted to root and checks its fingerprint before running it:</p>`) + pre(SCRIPT_MDM_MACOS('en')) +
          prose(`<p>A file dropped by the MDM is usually not quarantined; the ${c('xattr')} line does no harm otherwise. For the macOS permissions, a PPPC profile can target the agent signing identity for full disk access and accessibility, but this has to be qualified with each customer (an MDM may require a Developer ID). Screen recording cannot be granted by a profile: a click on the Mac is still needed for remote control. Without an MDM, the per-device procedure is ${a(P.macos, 'here')}; the detail is in the ${depot('docs/exploitation/deploiement-en-masse.md', 'bulk deployment guide')} and the ${depot('docs/exploitation/agent-macos.md', 'macOS repository documentation')}.</p>`)
      }
    ])
  },

  'doc-maj': {
    path: '/en/docs/updates/',
    crumb: 'Updates',
    title: 'Update PALMI: the instance, then the agents by campaign',
    description: 'Upgrade a self-hosted PALMI instance (backup, new tag, images, logs), then update the agents by campaign from the console.',
    kick: 'Documentation · Updates',
    h1: 'Update the instance, then the agents.',
    lede: 'Update the server first, then the agents: the gateway refuses an agent newer than itself. Back up, change the image tag, restart the stack, then publish the new agent version and start a campaign from the console.',
    resume: 'Backup, new tag, docker compose up, then agent update campaign.',
    body: construire([
      {
        title: 'Before you deploy',
        id: 'before-you-deploy',
        html: prose(`<p>Before any deployment, assess the risks associated with PALMI’s administration privileges. Limit access to the console and to authorised accounts, protect credentials, plan for backups and test their restoration. Consult the ${ext(LIENS.securite, 'security policy')} for the supported versions and for alerts; test updates in your own environment before applying them, according to your procedures.</p>`)
      },
      {
        title: 'How do I update the instance?',
        id: 'instance',
        intro: 'Agents lose their session while the server restarts and reconnect on their own.',
        steps: [
          {
            t: 'Update with the script',
            h: prose(`<p>Make a full backup (${a(P.sauvegarde, 'dedicated page')}) before any upgrade. The ${c('install.sh')} script (see ${a(P.installation, 'installation')}) refuses to update without a backup under 24 hours old in ${c('RMM_BACKUP_DIR')}, refuses an older version, switches the deployment files to the new tag, updates the three images, restarts the stack, checks that the agents certificate fingerprint has not changed, then runs ${c('check')}. Replace ${c('X.Y.Z')} with the target version (for example ${c(V_SERVEUR)}).</p>`) + pre(CMD_MAJ_SCRIPT('X.Y.Z')) +
              prose(`<p>For the script to make the backup itself when it finds no recent one, also give it the age public keys and the signing key (${a(P.sauvegarde, 'backup')}):</p>`) + pre(CMD_MAJ_AVEC_SAUVEGARDE('X.Y.Z')) +
              prose(`<p>${c('--sans-sauvegarde')} lifts this requirement, with no possible rollback: keep it for a test instance.</p>`) + pre(CMD_MAJ_SANS_SAUVEGARDE('X.Y.Z')) +
              prose(`<p>The update script is the copy downloaded at ${a(P.installation, 'installation')} (download the latest again, same command); ${APRES}, it is also in ${c('/opt/rmm/deploy/install.sh')}. It refuses an instance whose images are not the public images (built on the host with ${c('--construire')}), a folder that is not a git clone or whose tracked files were modified: the update is then done by hand.</p>`) +
              prose(`<p>By hand: replace ${c('NEW-TAG')} with the target tag; in ${c('.env')}, the three variables ${c('RMM_SERVER_IMAGE')}, ${c('RMM_CONSOLE_IMAGE')} and ${c('RMM_CADDY_IMAGE')} must carry that same tag.</p>`) + pre(CMD_MAJ('NEW-TAG'))
          },
          {
            t: 'Check the startup',
            h: prose(`<p>${c('console-migrate')} replays the console migration, ${c('rmm-server')} applies its migrations at startup: the logs should show both without errors. No downgrade migration is provided: rollback means restoring the backup taken just before. On an instance older than the split PostgreSQL roles, run ${c('./generate-secrets.sh')} before ${c('docker compose up -d')}.</p>`)
          }
        ]
      },
      {
        title: 'How do I update the agents?',
        id: 'agents',
        intro: 'Updates run by campaign, batch by batch; an agent that fails to reconnect falls back to the old version on its own.',
        steps: [
          {
            t: 'Import the new version into the console',
            h: prose(`<p>Since version ${VA}, the agents are public on the release server: one command imports them into the instance catalog (${c('Agent updates')} › ${c('Published versions')}). It runs on the instance administrator workstation, with Node 20 or later: the server opens no outbound connection. It needs a full copy of the repository, on its default branch or at the tag of your version ${APRES} (the import script is not in tag ${VA}): ${c('/opt/rmm')} only holds the deployment.</p>`) + pre(CMD_CLONE_OUTILS(LIENS.code, 'en')) +
              prose(`<p>The API token is the JWT of an instance administrator. Get it with ${c('tools/recette/api.sh')}, the password alone in a 0600 file (never as an argument); the last command prints the token:</p>`) + pre(CMD_JETON_API('en')) +
              prose('<p>Then run the import and paste the token when prompted (read without echo, passed through the environment, never as an argument):</p>') + pre(CMD_IMPORT_AGENTS('en')) +
              prose(`<p>The command above uses ${c('--version')} to pin the agent version of this documentation; without it, the latest public release is taken. The ${c('--dry-run')} option downloads and checks without publishing anything. For each system, the script checks the SHA-256 of every file against the public page and the manifest before the first upload: a mismatching fingerprint stops the import without publishing anything. It can be rerun: a file already published with the same fingerprint is skipped. For a mirror of the releases, ${c('--public-url')}. ${APRES[0].toUpperCase() + APRES.slice(1)}, the console shows this command, without ${c('--version')}, with your instance address while the catalog is empty. Run the import again for every new version, with its number. What it publishes:</p>`) +
              table(['System', 'Published'], [
                ['Windows', `${c('rmm-agent.exe')}, x64 and ARM64 (Binary type: update and installer)`],
                ['Linux', 'the bare binary, x86_64 and aarch64: it is what campaigns send. The .deb and .rpm packages (Package type) only serve to install from “Add a device”'],
                ['macOS', 'the universal binary, for Apple Silicon and Intel (Binary type)'],
                ['Android', 'the universal APK']
              ], 'Files published per system') + prose(`<p>The server refuses to replace an already published version: a different fingerprint requires bumping the version. Details: ${depot('docs/exploitation/deploiement-en-masse.md', 'bulk deployment')} and ${depot('docs/exploitation/binaires-agent.md', 'agent binaries')}.</p>`)
          },
          {
            t: 'Start the campaign',
            h: prose(`<p>In ${c('Agent updates')}, create a campaign to the published version: it offers it to devices in batches. Each agent checks the received file, tries the new version and falls back to the old one if it fails to connect to the server. On Android, the user confirms the installation on the phone; on macOS, the full disk access permission stays granted after the update.</p>`)
          }
        ]
      }
    ])
  },

  'doc-sauvegarde': {
    path: '/en/docs/backup-restore/',
    crumb: 'Backup and restore',
    title: 'PALMI backup and restore: encrypted, signed, tested',
    description: 'Back up a PALMI instance (database, cryptographic material, packages, configuration) with age encryption and a signature, verify a backup and restore a blank server.',
    kick: 'Documentation · Backup',
    h1: 'Back up, verify, restore.',
    lede: 'Four elements are backed up separately: the PostgreSQL database, the server cryptographic material, the package repository and the configuration. The repository scripts encrypt them with age and sign the manifest. Losing the cryptographic material forces a reinstall of the whole fleet.',
    resume: 'sauvegarder.sh, verifier.sh and restaurer.sh: age encryption, signed manifest.',
    body: construire([
      {
        title: 'How do I back up an instance?',
        id: 'sauvegarde',
        steps: [
          {
            t: 'Create the encryption and signing keys',
            h: prose(`<p>Encryption uses ${ext('https://age-encryption.org', 'age')} (${c('sudo apt install age')} on Debian and Ubuntu). The private key never goes on the server: keep it offline, in two copies in two places; losing it makes every backup unusable. The signing key lives on the server, and its public key is copied off the server.</p>`) + pre(CMD_SAUVEGARDE_CLES('en'))
          },
          {
            t: 'Run a backup',
            h: pre(CMD_SAUVEGARDER) + prose(`<p>The script dumps the database hot in a single transaction, encrypts on the fly (no clear dump on disk), archives the cryptographic material and the package repository, encrypts ${c('.env')}, then signs the manifest. ${c('--conserver')} sets how many backups are kept (14 by default).</p>`)
          },
          {
            t: 'Schedule it and copy it off the server',
            h: prose('<p>At least one backup a day, for example at 2:30 am in /etc/cron.d, with an alert on a non-zero exit code:</p>') + pre(CRON_SAUVEGARDE) + prose('<p>Copy every backup off the server (another machine, object storage, offline media): a backup left on a lost disk is useless. It is encrypted, except the signed manifest, which holds no secret.</p>')
          },
          {
            t: 'Verify the backup without restoring it',
            h: pre(CMD_VERIFIER_SAUVEGARDE) + prose('<p>With the keys, the script decrypts every file, checks the manifest signature (with the trusted copy of the public key) and the agents certificate fingerprint. Without an age key, it checks the manifest and the SHA-256 of every encrypted file, which can be done daily on the server.</p>')
          }
        ]
      },
      {
        title: 'How do I restore on a blank server?',
        id: 'restauration',
        steps: [
          {
            t: 'Prepare the blank server',
            h: prose(`<p>Follow the ${a(P.prerequis, 'requirements')} and fetch the repository and the images of the backed-up version (the manifest lists them). Do not start the stack: the restore refuses a stack that is not blank. Do not add the DNS records yet.</p>`)
          },
          {
            t: 'Run the restore',
            h: prose('<p>Under the operations account, with the age private key for the time of the restore and the trusted copy of the signing public key:</p>') + pre(CMD_RESTAURER) +
              prose('<p>The script verifies the signature, restores the configuration, writes the cryptographic material before the server first starts (otherwise it would generate new ones, which every agent would refuse), restores the database and the packages, starts the stack and compares the served fingerprint with the manifest one. A backup older than 30 days is refused without the dedicated option.</p>')
          },
          {
            t: 'Switch the DNS and resume backups',
            h: prose(`<p>Point ${c('console.example.com')} and ${c('agents.example.com')} to the new server: the fleet reconnects on its own. Remove the private key from the server, generate a new signing key and resume scheduled backups. The ${c('amorcage')} folder is not in the backup: if needed, create an administrator with ${c('console-admin admin create')}.</p>`)
          }
        ]
      },
      {
        title: 'How long is data kept?',
        id: 'retention',
        html: prose(`<p>Purges are run by the application itself, at startup then every hour, with no manual step. History (audit logs, terminal recordings, finished executions and deployments, expired sessions) is deleted after ${c('RMM_AUDIT_RETENTION_DAYS')} days (365 by default). An organization closed by the instance operator (${c('console-admin org end-contract')}) is locked at once, then deleted with its accounts ${c('RMM_CONTRACT_PURGE_DAYS')} days later (30 by default); the closure can be cancelled until then. Billing data is never deleted by the application.</p><p>Deleted data stays in backups for as long as they exist: with one backup a day and the default 14 copies kept, an organization deleted on day 30 is gone from backups by day 44 at the latest. ${c('RMM_RETENTION_DRY_RUN=true')} tries the purges without deleting anything: ${depot('docs/exploitation/conservation.md', 'repository retention guide')}.</p>`)
      },
      {
        title: 'Where is the detail?',
        html: prose(`<p>Restoring only the cryptographic material, losing the material, rollback after an upgrade, exit codes and rehearsal on a workstation: ${depot('docs/exploitation/sauvegarde.md', 'repository backup guide')}.</p>`)
      }
    ])
  },

  'doc-depannage': {
    path: '/en/docs/troubleshooting/',
    crumb: 'Troubleshooting',
    title: 'PALMI troubleshooting: certificate, fingerprint, IP list, offline agent',
    description: 'Real PALMI self-hosting errors and their fixes: ACME certificate, rejected fingerprint, console 403, locked IP list, offline agent, SmartScreen.',
    kick: 'Documentation · Troubleshooting',
    h1: 'Troubleshooting: real errors and their fixes.',
    lede: 'When something does not start, begin with the logs: docker compose logs followed by the service name. Here are the errors met in practice: certificate, agent fingerprint, console 403, locked IP list, offline agent, Windows warnings.',
    resume: 'ACME certificate, fingerprint, 403, IP list, offline agent, SmartScreen.',
    body: construire([
      {
        title: 'Where do I start?',
        html: prose(`<p>The server and console images have no shell or tool: ${c('docker compose exec rmm-server sh')} fails. Start with ${c('sudo sh install.sh check')} (step 4 of the installation): it verifies containers, DNS, HTTPS, agent passthrough and certificate. Then diagnose from another container of the network, for example ${c('docker compose exec caddy wget -qO- http://rmm-server:8080/readyz')} (200 when the database and the agent listener are ready). Everything runs in ${c('/opt/rmm/deploy/compose')}.</p>`)
      }
    ]),
    faq: [
      {
        titre: 'Server installation',
        questions: [
          { q: 'install.sh refuses --console-host or --agents-host: why?', a: `<p>Message “la version ${VERSION_SANS_NOUVEAUTES} ne lit pas RMM_CONSOLE_HOST / RMM_AGENTS_HOST”: free host names only apply ${APRES}. Install with the <code>console.DOMAIN</code> and <code>agents.DOMAIN</code> names, or a newer version with <code>--version</code>. The script also refuses two identical names: the console and the agents share port 443 and Caddy routes on the name.</p>` },
          { q: 'install.sh update says “aucune sauvegarde” (no backup): what now?', a: `<p>The update requires a signed backup less than 24 hours old in <code>RMM_BACKUP_DIR</code>. Make it with <code>sauvegarder.sh</code> (Backup page), or give the script <code>RMM_BACKUP_RECIPIENTS</code> and <code>RMM_BACKUP_SIGNING_KEY</code> so it makes it itself. Nothing changed on the instance.</p>` },
          { q: 'A service restarts in a loop: what should I check?', a: `<p>Its logs: <code>docker compose logs SERVICE-NAME</code>. The server and the console name the invalid variable. If <code>console-migrate</code> fails, database access or the password of the <code>rmm</code> role is at fault.</p>` },
          { q: 'The console has no certificate (ACME error): what can I do?', a: `<p>Check that the name <code>console.example.com</code> points to the server, that port 80 is open (ACME challenge) and read <code>docker compose logs caddy</code>. The certificate is requested on the first visit.</p>` },
          { q: 'console-admin says “bind source path does not exist”: why?', a: `<p>The <code>deploy/compose/amorcage</code> folder does not exist. Create it before any console-admin command: <code>mkdir -m 700 amorcage</code>.</p>` },
          { q: 'console-admin says “unreadable (EACCES)” or “cannot write”?', a: `<p>The command was run without <code>--user "$(id -u):$(id -g)"</code>, or the amorcage folder belongs to another account: <code>sudo chown "$(id -u):$(id -g)" amorcage</code>. For “accessible to other accounts”, run <code>chmod 600</code> on the password file.</p>` },
          { q: 'console-admin says the rmm schema is missing or incomplete?', a: `<p>The server has not finished its migrations. Wait for <code>readyz</code> to answer, see <code>docker compose logs rmm-server</code>.</p>` },
          { q: 'console-migrate fails on Better Auth tables: what can I do?', a: `<p>The message names the schema, the table and the columns involved, and nothing was changed. It happens when the database is shared with other software: give PALMI a dedicated PostgreSQL database. Detailed procedure in the repository guide (Diagnostic section, in French).</p>` }
        ]
      },
      {
        titre: 'Console and access',
        questions: [
          { q: 'The console answers 403 Forbidden: is the IP list locked?', a: `<p>It is the instance IP list (variable <code>RMM_CONSOLE_ALLOWED_CIDRS</code>, applied by Caddy then by the console) or an organization list. From an SSH session on the server you regain control without going through the console. For the instance list, empty the variable and restart Caddy and the console:</p>${pre(CMD_LISTE_IP_INSTANCE)}<p>For an organization list, add your address for a limited time with the CLI:</p>${pre(CMD_LISTE_IP('en'))}<p>The reason (<code>--reason</code>) is mandatory and recorded in the audit log. Afterwards, prefer the stable egress address of a VPN over personal addresses.</p>` },
          { q: 'An IPv6 client shows the Docker gateway address: why?', a: `<p>Docker is not using <code>ip6tables</code> or the network was not recreated dual-stack. Enable <code>ip6tables</code> (Docker 27 or newer) or publish on IPv4 only, see the Requirements page.</p>` }
        ]
      },
      {
        titre: 'Agents',
        questions: [
          { q: 'The agent rejects the server with “different certificate”: what can I do?', a: `<p>The pinned fingerprint no longer matches: the server cryptographic material was lost or regenerated, or the fingerprint given at install time is wrong. Compare the <code>--pin</code> value with <code>docker compose exec rmm-server /usr/local/bin/rmm-server cert-fingerprint</code>. A regenerated identity forces agents to be reinstalled: that is why the material is backed up.</p>` },
          { q: 'The agent cannot connect or stays offline: what should I check?', a: `<p>From the device, outbound TCP 443 to <code>agents.example.com</code> must be open. On the server, <code>openssl s_client -connect agents.example.com:443 -servername agents.example.com</code> must show the PALMI server certificate. On the device, the service is called <code>rmm-agent</code> (logs: <code>C:\\ProgramData\\rmm\\logs\\agent.log</code> on Windows, <code>journalctl -u rmm-agent</code> on Linux). Also check that the token is neither expired nor used up.</p>` },
          { q: 'I lost an enrollment token: how do I get it back?', a: `<p>You cannot: the database keeps only its fingerprint. Create another with <code>console-admin enrollment create</code> or in the console, and revoke the old one with <code>enrollment revoke</code>.</p>` },
          { q: 'Windows shows SmartScreen or the antivirus blocks rmm-agent.exe: what now?', a: `<p>A file downloaded by a browser carries the Internet origin mark: check its SHA-256 against the release SHA256SUMS file, then clear the mark with <code>Unblock-File -Path .\\rmm-agent.exe</code>. A remote-control agent is flagged by heuristic engines: set antivirus exclusions (for Microsoft Defender, <code>Add-MpPreference -ExclusionPath</code> on <code>C:\\ProgramData\\rmm</code> and <code>C:\\Program Files\\rmm</code>), through GPO or Intune on a fleet.</p>` },
          { q: 'macOS refuses to open the agent or “Operation not permitted”: what now?', a: `<p>The install.sh script removes the quarantine attribute from the verified binary; never disable Gatekeeper. “Operation not permitted” in console commands means full disk access was not granted to <code>/Library/Application Support/rmm-agent/bin/rmm-agent</code> (System Settings › Privacy & Security).</p>` },
          { q: 'Android: accessibility is greyed out, what can I do?', a: `<p>Android blocks accessibility services for apps installed from a file: allow restricted settings in the app page (⋮ menu), then try again.</p>` }
        ]
      }
    ]
  }
}

ajouterSuites(DOCS_EN, 'en', { kick: 'Next step', titre: 'Keep going' })
