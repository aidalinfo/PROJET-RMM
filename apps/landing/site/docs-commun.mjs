// Documentation d'auto-hébergement (issue #211) : structure, outils de composition et commandes communes
// au français (docs-fr.mjs) et à l'anglais (docs-en.mjs). Les commandes sont écrites UNE fois ici : ce sont
// celles de docs/exploitation/installation.md, sauvegarde.md et binaires-agent.md, vérifiées contre
// deploy/compose/, deploy/backup/ et la CLI `console-admin` (apps/console/server/lib/cli/main.ts).
// Les adresses de téléchargement viennent de telechargements.mjs (seule constante de configuration).
import { cards, esc } from './composants.mjs'
import { adresseRelease, IMAGES, TAG, V_AGENTS, VERSION_NOUVEAUTES } from './telechargements.mjs'
import { LIENS } from './textes.mjs'

/**
 * Pages de la documentation : clé, parent (fil d'Ariane), icône, `howto` (page procédurale : données
 * structurées HowTo) et page suivante du parcours (`suite`). Ajoutées au manifeste par pages.mjs.
 */
export const STRUCTURE_DOCS = [
  { key: 'doc', parent: 'accueil', icon: 'i-download', doc: true, suite: 'doc-prerequis' },
  { key: 'doc-prerequis', parent: 'doc', icon: 'i-dns', doc: true, suite: 'doc-installation' },
  { key: 'doc-installation', parent: 'doc', icon: 'i-rocket-launch', doc: true, howto: true, suite: 'doc-admin' },
  { key: 'doc-admin', parent: 'doc', icon: 'i-vpn-key', doc: true, howto: true, suite: 'doc-appareil' },
  { key: 'doc-appareil', parent: 'doc', icon: 'i-computer', doc: true, suite: 'doc-masse' },
  { key: 'doc-windows', parent: 'doc-appareil', icon: 'i-computer', doc: true, howto: true, suite: 'doc-masse' },
  { key: 'doc-linux', parent: 'doc-appareil', icon: 'i-terminal', doc: true, howto: true, suite: 'doc-masse' },
  { key: 'doc-macos', parent: 'doc-appareil', icon: 'i-computer', doc: true, howto: true, suite: 'doc-masse' },
  { key: 'doc-android', parent: 'doc-appareil', icon: 'i-screen-share', doc: true, howto: true, suite: 'doc-masse' },
  { key: 'doc-masse', parent: 'doc', icon: 'i-rocket-launch', doc: true, howto: true, suite: 'doc-maj' },
  { key: 'doc-maj', parent: 'doc', icon: 'i-sync', doc: true, howto: true, suite: 'doc-sauvegarde' },
  { key: 'doc-sauvegarde', parent: 'doc', icon: 'i-history', doc: true, howto: true, suite: 'doc-depannage' },
  { key: 'doc-depannage', parent: 'doc', icon: 'i-policy', doc: true }
]

/** Date de dernière modification du contenu de la documentation (données structurées, `lastmod`). */
export const MAJ_DOCS = '2026-12-17'

// ---------- Composition ----------

/** Bloc de code : le texte est échappé, jamais interprété. */
export const pre = (code) => `<pre class="code"><code>${esc(code.replace(/\n$/, ''))}</code></pre>`

/** Code en ligne. */
export const c = (code) => `<code>${esc(code)}</code>`

/** Lien externe vers une release publique d'un canal (texte libre). */
export const releaseLien = (canal, texte) => `<a href="${adresseRelease(canal)}" rel="noopener">${texte}</a>`

/** Liste ordonnée d'étapes numérotées à partir de `depart` ; chaque étape a un titre (h3) et un corps. */
function listeEtapes (steps, depart) {
  return `<ol class="pas" start="${depart}">\n${steps.map((s, i) => `<li id="etape-${depart + i}"><h3>${s.t}</h3>${s.h}</li>`).join('\n')}\n</ol>`
}

/**
 * Sections d'une page : `{ title, intro?, id?, html?, steps? }`. Les étapes (`steps`) de toute la page sont
 * numérotées de bout en bout ; le même tableau alimente la liste visible et les données HowTo (gabarit).
 */
export function construire (sections) {
  let n = 1
  return sections.map((s) => {
    const steps = s.steps ?? []
    const body = `${s.html ?? ''}${steps.length ? `${s.html ? '\n' : ''}${listeEtapes(steps, n)}` : ''}`
    n += steps.length
    return { title: s.title, kick: s.kick, id: s.id, intro: s.intro, body, steps }
  })
}

/** Ajoute à chaque page son « étape suivante » (carte) à partir de la structure et des textes de la langue. */
export function ajouterSuites (docs, lang, libelle) {
  for (const s of STRUCTURE_DOCS) {
    if (!s.suite) continue
    const cible = docs[s.suite]
    const contenu = docs[s.key]
    contenu.body.push({
      kick: libelle.kick,
      title: libelle.titre,
      body: cards([{ icon: STRUCTURE_DOCS.find((q) => q.key === s.suite).icon, title: cible.crumb, text: cible.resume, href: cible.path }], lang, { two: true }),
      steps: []
    })
  }
  return docs
}

// ---------- Commandes communes (vérifiées, voir l'en-tête) ----------

/** Variables du `.env` à poser pour tirer les images publiques de la version documentée. */
export const ENV_IMAGES = Object.entries(IMAGES).map(([k, v]) => `${k}=${v}`).join('\n')

/** Récupérer le dépôt au tag de la version (le compose, le Caddyfile et les rôles doivent correspondre aux images). */
export const CMD_DEPOT = (urlDepot) => `sudo install -d -o "$(id -u)" -g "$(id -g)" /opt/rmm
git clone ${urlDepot}.git /opt/rmm
cd /opt/rmm
git checkout ${TAG}
cd deploy/compose`

export const CMD_ENV = `cp .env.example .env
./generate-secrets.sh
$EDITOR .env`

export const CMD_DEMARRAGE = `docker compose pull rmm-server console caddy
docker compose up -d --no-build
docker compose ps`

export const CMD_VERIFIER = `curl -sSI https://console.example.com/ | head -1
docker compose exec caddy wget -qO- http://rmm-server:8080/readyz
docker compose exec rmm-server /usr/local/bin/rmm-server cert-fingerprint`

export const CMD_EMPREINTE = 'docker compose exec rmm-server /usr/local/bin/rmm-server cert-fingerprint'

export const CMD_DOSSIER_AMORCAGE = `cd /opt/rmm/deploy/compose
mkdir -m 700 amorcage
cp amorcage.example.yml amorcage/amorcage.yml
chmod 600 amorcage/amorcage.yml
$EDITOR amorcage/amorcage.yml`

export const AMORCAGE_YAML = `admin:
  email: alice.martin@example.com
  name: Alice Martin
  password:
    from: stdin
organizations:
  - slug: interne
    name: Exemple Informatique (interne)
    internal: true
    groups:
      - name: Postes internes
    enrollmentTokens:
      - group: Postes internes
        label: Déploiement initial
        output: /amorcage/jeton-interne-postes
  - slug: cabinet-dupont
    name: Cabinet Dupont
    groups:
      - name: Postes`

export const AMORCAGE_YAML_EN = `admin:
  email: alice.martin@example.com
  name: Alice Martin
  password:
    from: stdin
organizations:
  - slug: internal
    name: Example IT (internal)
    internal: true
    groups:
      - name: Internal workstations
    enrollmentTokens:
      - group: Internal workstations
        label: Initial rollout
        output: /amorcage/internal-workstations-token
  - slug: dupont-firm
    name: Dupont Firm
    groups:
      - name: Workstations`

export const CMD_AMORCAGE = `cd /opt/rmm/deploy/compose
read -rs MDP_ADMIN
printf '%s' "$MDP_ADMIN" | docker compose run --rm -T --user "$(id -u):$(id -g)" \\
  console-admin bootstrap --config /amorcage/amorcage.yml 2>&1 | tee amorcage/amorcage-$(date +%F).log
unset MDP_ADMIN`

export const CMD_JETON = (org, groupe, libelle, sortie, usages = 1) => `CLI="docker compose run --rm --user $(id -u):$(id -g) console-admin"
$CLI enrollment create --org ${org} --group "${groupe}" --label "${libelle}" \\
  --valid-days 7 --max-uses ${usages} --output /amorcage/${sortie}`

/** Installation de l'agent Windows : jeton lu au clavier puis transmis sur l'entrée standard. */
export const CMD_WINDOWS = (jeton) => `$token = Read-Host -Prompt "${jeton}"; $token | .\\rmm-agent.exe install --server-url 'wss://agents.example.com/agent' --pin 'EMPREINTE' --enrollment-token-file -`

/** Installation de l'agent Linux (après le paquet) : jeton lu sans écho, transmis sur l'entrée standard. */
export const CMD_LINUX_INSTALL = (jeton) => `IFS= read -rs -p '${jeton}' RMM_TOKEN && echo
printf '%s' "$RMM_TOKEN" | sudo rmm-agent install --server-url wss://agents.example.com/agent --pin EMPREINTE --enrollment-token-file -
unset RMM_TOKEN`

export const CMD_MACOS_INSTALL = (jeton) => `IFS= read -rs -p '${jeton}' RMM_TOKEN && echo
printf '%s' "$RMM_TOKEN" | sudo ./install.sh --server-url wss://agents.example.com/agent --pin EMPREINTE --enrollment-token-file -
unset RMM_TOKEN`

export const CMD_SAUVEGARDE_CLES = (lang) => `${lang === 'fr' ? '# Sur votre poste, PAS sur le serveur :' : '# On your workstation, NOT on the server:'}
age-keygen -o rmm-sauvegarde.age.key
age-keygen -y rmm-sauvegarde.age.key > rmm-sauvegarde.age.pub
age-keygen -o rmm-materiel.age.key
age-keygen -y rmm-materiel.age.key > rmm-materiel.age.pub
${lang === 'fr' ? '# Sur le serveur : seulement les clés publiques (copiées par scp)' : '# On the server: public keys only (copied with scp)'}
sudo install -d -m 0755 /etc/rmm
sudo install -m 0644 rmm-sauvegarde.age.pub rmm-materiel.age.pub /etc/rmm/
sudo ssh-keygen -t ed25519 -N '' -C rmm-sauvegarde -f /etc/rmm/rmm-sauvegarde-signature`

export const CMD_SAUVEGARDER = `sudo /opt/rmm/deploy/backup/sauvegarder.sh \\
  --destination /srv/sauvegardes-rmm \\
  --destinataires /etc/rmm/rmm-sauvegarde.age.pub \\
  --destinataires-materiel /etc/rmm/rmm-materiel.age.pub \\
  --cle-signature /etc/rmm/rmm-sauvegarde-signature \\
  --conserver 14`

export const CRON_SAUVEGARDE = `30 2 * * * root /opt/rmm/deploy/backup/sauvegarder.sh --destination /srv/sauvegardes-rmm --destinataires /etc/rmm/rmm-sauvegarde.age.pub --destinataires-materiel /etc/rmm/rmm-materiel.age.pub --cle-signature /etc/rmm/rmm-sauvegarde-signature >> /var/log/rmm-sauvegarde.log 2>&1`

export const CMD_VERIFIER_SAUVEGARDE = `/opt/rmm/deploy/backup/verifier.sh --cle-publique-signature rmm-sauvegarde-signature.pub \\
  --identite rmm-sauvegarde.age.key \\
  --identite-materiel rmm-materiel.age.key /srv/sauvegardes-rmm/rmm-20261127T023000Z`

export const CMD_RESTAURER = `/opt/rmm/deploy/backup/restaurer.sh \\
  --identite /media/cle/rmm-sauvegarde.age.key \\
  --identite-materiel /media/cle/rmm-materiel.age.key \\
  --cle-publique-signature /media/cle/rmm-sauvegarde-signature.pub \\
  /srv/restauration/rmm-20261127T023000Z`

export const CMD_MAJ = (urlTag) => `cd /opt/rmm/deploy/backup && sudo ./sauvegarder.sh --destination /srv/sauvegardes-rmm --destinataires /etc/rmm/rmm-sauvegarde.age.pub --destinataires-materiel /etc/rmm/rmm-materiel.age.pub --cle-signature /etc/rmm/rmm-sauvegarde-signature
cd /opt/rmm
git fetch --tags
git checkout ${urlTag}
cd deploy/compose
$EDITOR .env
docker compose pull rmm-server console caddy
docker compose up -d --no-build
docker compose logs console-migrate rmm-server`

/** Reprise après verrouillage par la liste d'IP d'une organisation (installation.md § 11, E8). */
export const CMD_LISTE_IP = (lang) => `cd /opt/rmm/deploy/compose
CLI="docker compose run --rm --user $(id -u):$(id -g) console-admin"
$CLI org list
$CLI ip-allowlist list --org ${lang === 'fr' ? 'cabinet-dupont' : 'dupont-firm'}
$CLI ip-allowlist add --org ${lang === 'fr' ? 'cabinet-dupont' : 'dupont-firm'} --cidr 203.0.113.7 --label "${lang === 'fr' ? 'reprise incident' : 'incident recovery'}" \\
  --expires-days 2 --reason "${lang === 'fr' ? 'console inaccessible depuis le nouveau VPN' : 'console unreachable from the new VPN'}"`

export const CMD_LISTE_IP_INSTANCE = `cd /opt/rmm/deploy/compose
sed -i 's/^RMM_CONSOLE_ALLOWED_CIDRS=.*/RMM_CONSOLE_ALLOWED_CIDRS=/' .env
docker compose up -d caddy console`

export const CMD_DEFENDER = `Add-MpPreference -ExclusionPath 'C:\\ProgramData\\rmm','C:\\Program Files\\rmm'
Add-MpPreference -ExclusionProcess 'C:\\Program Files\\rmm\\*'`

/** Dossier réservé à SYSTEM et aux administrateurs (même valeur que apps/console/app/utils/install-command.ts, issue #299). */
const SDDL_DOSSIER_PRIVE = 'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)'

/** Script de déploiement Windows (GPO, Intune) : exécuté en SYSTEM, idempotent. */
export const SCRIPT_WINDOWS = `$serveur = 'wss://agents.example.com/agent'
$pin     = 'EMPREINTE'
$partage = '\\\\serveur-fichiers\\palmi$'
$attendu = 'SHA256-DU-FICHIER-RMM-AGENT-EXE'

if (Get-Service rmm-agent -ErrorAction SilentlyContinue) { exit 0 }   # déjà installé

$ErrorActionPreference = 'Stop'
# Dossier neuf à nom aléatoire, réservé à SYSTEM et aux administrateurs dès sa création
$dossier = Join-Path $env:ProgramFiles ('rmm-install-' + [guid]::NewGuid().ToString('N'))
if (Test-Path -LiteralPath $dossier) { exit 1 }
$droits = New-Object System.Security.AccessControl.DirectorySecurity
$droits.SetSecurityDescriptorSddlForm('${SDDL_DOSSIER_PRIVE}')
[void][System.IO.Directory]::CreateDirectory($dossier, $droits)
$code = 1
try {
  $exe = Join-Path $dossier 'rmm-agent.exe'
  Copy-Item -LiteralPath "$partage\\rmm-agent.exe" -Destination $exe
  if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -eq $attendu) {
    $ErrorActionPreference = 'Continue'
    $global:LASTEXITCODE = 1
    & $exe install --server-url $serveur --pin $pin --enrollment-token-file "$partage\\jeton.txt"
    $code = $LASTEXITCODE
  }
} finally { Remove-Item -LiteralPath $dossier -Recurse -Force -ErrorAction SilentlyContinue }
exit $code`

export const ANSIBLE_DEBIAN = `- hosts: postes_debian
  become: true
  vars:
    palmi_serveur: wss://agents.example.com/agent
    palmi_pin: EMPREINTE
    # palmi_jeton : dans un fichier chiffré par ansible-vault, jamais en clair dans le dépôt
  tasks:
    - name: Copier le paquet de l'agent
      ansible.builtin.copy:
        src: files/rmm-agent.deb
        dest: /root/rmm-agent.deb
        mode: "0644"

    - name: Installer le paquet
      ansible.builtin.apt:
        deb: /root/rmm-agent.deb

    - name: Déposer le jeton d'enrôlement (lisible de root seul)
      ansible.builtin.copy:
        content: "{{ palmi_jeton }}"
        dest: /root/palmi-jeton
        mode: "0600"
      no_log: true

    - name: Enrôler le poste
      ansible.builtin.command:
        cmd: >-
          rmm-agent install --server-url {{ palmi_serveur }} --pin {{ palmi_pin }}
          --enrollment-token-file /root/palmi-jeton
        creates: /etc/rmm-agent/agent.toml

    - name: Supprimer le fichier du jeton
      ansible.builtin.file:
        path: /root/palmi-jeton
        state: absent`

export const ANSIBLE_DEBIAN_EN = ANSIBLE_DEBIAN
  .replace('postes_debian', 'debian_workstations')
  .replace('palmi_pin: EMPREINTE', 'palmi_pin: FINGERPRINT')
  .replace("dans un fichier chiffré par ansible-vault, jamais en clair dans le dépôt", 'in an ansible-vault encrypted file, never in clear text in the repository')
  .replace("Copier le paquet de l'agent", 'Copy the agent package')
  .replace('Installer le paquet', 'Install the package')
  .replace("Déposer le jeton d'enrôlement (lisible de root seul)", 'Drop the enrollment token (readable by root only)')
  .replace('Enrôler le poste', 'Enroll the device')
  .replace('Supprimer le fichier du jeton', 'Delete the token file')
  .replaceAll('palmi_jeton', 'palmi_token')
  .replaceAll('palmi-jeton', 'palmi-token')
  .replaceAll('palmi_serveur', 'palmi_server')

export const SCRIPT_WINDOWS_EN = SCRIPT_WINDOWS
  .replace('serveur-fichiers', 'file-server')
  .replaceAll('jeton.txt', 'token.txt')
  .replace("# déjà installé", '# already installed')
  .replaceAll('$serveur', '$server')
  .replaceAll('$partage', '$share')
  .replaceAll('$attendu', '$expected')
  .replace('# Dossier neuf à nom aléatoire, réservé à SYSTEM et aux administrateurs dès sa création', '# New folder with a random name, restricted to SYSTEM and administrators from its creation')
  .replaceAll('$dossier', '$folder')
  .replaceAll('$droits', '$rights')
  .replace('SHA256-DU-FICHIER-RMM-AGENT-EXE', 'SHA256-OF-RMM-AGENT-EXE')
  .replaceAll('$code', '$rc')
  .replace('EMPREINTE', 'FINGERPRINT')

/** Un tableau des fichiers à télécharger, par système (canaux de telechargements.mjs). */
export function tableauTelechargements (lang, V) {
  const L = lang === 'fr'
    ? { tete: ['Système', 'Ce que contient la release', 'Page de téléchargement'], lien: `Release ${V}`, cap: 'Releases publiques des agents' }
    : { tete: ['System', 'What the release contains', 'Download page'], lien: `Release ${V}`, cap: 'Public agent releases' }
  const lignes = lang === 'fr'
    ? [
        ['Windows x64', '<code>rmm-agent.exe</code>, <code>SHA256SUMS</code>', 'windows-x64'],
        ['Windows ARM64', '<code>rmm-agent.exe</code>, <code>SHA256SUMS</code>', 'windows-arm64'],
        ['Linux (.deb, .rpm)', 'Paquets <code>.deb</code> et <code>.rpm</code>, x86_64 et aarch64', 'linux-paquets'],
        ['Linux x86_64 (binaire)', 'Binaire <code>rmm-agent</code> nu (mise à jour de l’agent)', 'linux-x86_64'],
        ['Linux aarch64 (binaire)', 'Binaire <code>rmm-agent</code> nu (mise à jour de l’agent)', 'linux-aarch64'],
        ['macOS', 'Archive d’installation <code>.tar.gz</code> et binaire universel', 'macos'],
        ['Android', 'APK universel', 'android']
      ]
    : [
        ['Windows x64', '<code>rmm-agent.exe</code>, <code>SHA256SUMS</code>', 'windows-x64'],
        ['Windows ARM64', '<code>rmm-agent.exe</code>, <code>SHA256SUMS</code>', 'windows-arm64'],
        ['Linux (.deb, .rpm)', '<code>.deb</code> and <code>.rpm</code> packages, x86_64 and aarch64', 'linux-paquets'],
        ['Linux x86_64 (binary)', 'Bare <code>rmm-agent</code> binary (agent update)', 'linux-x86_64'],
        ['Linux aarch64 (binary)', 'Bare <code>rmm-agent</code> binary (agent update)', 'linux-aarch64'],
        ['macOS', 'Installation archive <code>.tar.gz</code> and universal binary', 'macos'],
        ['Android', 'Universal APK', 'android']
      ]
  return {
    tete: L.tete,
    legende: L.cap,
    lignes: lignes.map(([os, contenu, canal]) => [os, contenu, releaseLien(canal, L.lien)])
  }
}

/** Adresse du script d'installation en une commande (deploy/install.sh, issue #209) : le dépôt public. */
const SCRIPT_INSTALL = `${LIENS.code.replace('https://github.com/', 'https://raw.githubusercontent.com/')}/main/deploy/install.sh`

/** Installation en une commande : télécharger, lire, lancer (domaine et courriel à adapter). */
export const CMD_INSTALL_TELECHARGER = (lang) => `curl -fsSLO ${SCRIPT_INSTALL}
less install.sh${lang === 'en' ? '   # read it before running it as root' : '   # le lire avant de le lancer en root'}`

export const CMD_INSTALL = 'sudo sh install.sh --domain example.com --admin-email alice@example.com'

/** Santé de bout en bout et mise à jour de l'instance par le même script. */
export const CMD_CHECK = 'sudo sh install.sh check'
export const CMD_MAJ_SCRIPT = (tag) => `sudo RMM_BACKUP_DIR=/srv/sauvegardes-rmm sh install.sh update --version ${tag}`

/**
 * Mention des nouveautés de #209 et #210 (noms d'hôte libres, install.sh dans le dépôt de l'instance, import
 * affiché par la console), apportées par la version `VERSION_NOUVEAUTES` : « depuis la v0.17.0 ».
 */
export const APRES_VERSION = {
  fr: `depuis la v${VERSION_NOUVEAUTES}`,
  en: `since v${VERSION_NOUVEAUTES}`
}

/** Mise à jour sans sauvegarde (install.sh update --sans-sauvegarde) : aucun retour arrière possible. */
export const CMD_MAJ_SANS_SAUVEGARDE = (tag) => `sudo sh install.sh update --version ${tag} --sans-sauvegarde`

/** Mise à jour avec sauvegarde faite par le script (sauvegarder.sh lit ces variables, sauvegarde.md § 3). */
export const CMD_MAJ_AVEC_SAUVEGARDE = (tag) => `sudo RMM_BACKUP_DIR=/srv/sauvegardes-rmm \\
  RMM_BACKUP_RECIPIENTS=/etc/rmm/rmm-sauvegarde.age.pub \\
  RMM_BACKUP_KEYS_RECIPIENTS=/etc/rmm/rmm-materiel.age.pub \\
  RMM_BACKUP_SIGNING_KEY=/etc/rmm/rmm-sauvegarde-signature \\
  sh install.sh update --version ${tag}`

/** Copie des outils du dépôt (branche par défaut) sur le poste de l'administrateur, pour l'import des agents. */
export const CMD_CLONE_OUTILS = (urlDepot, lang) => `${lang === 'en' ? '# On the instance administrator workstation, NOT in /opt/rmm (it has no tools/ folder)' : '# Sur le poste de l’administrateur de l’instance, PAS dans /opt/rmm (il n’a pas le dossier tools/)'}
git clone ${urlDepot}.git palmi
cd palmi`

/**
 * Jeton d'API (JWT) d'un administrateur de l'instance par tools/recette/api.sh (login puis token) : mot de
 * passe seul dans un fichier 0600 (RMM_PASSWORD_FILE), jamais en argument.
 */
export const CMD_JETON_API = (lang) => `${lang === 'en' ? '# The password alone in a 0600 file, never as an argument' : '# Le mot de passe seul dans un fichier 0600, jamais en argument'}
install -m 0600 /dev/null "$HOME/.palmi-mdp" && $EDITOR "$HOME/.palmi-mdp"
export RMM_BASE_URL=https://console.example.com
RMM_PASSWORD_FILE="$HOME/.palmi-mdp" tools/recette/api.sh login alice@example.com
tools/recette/api.sh token
rm -f "$HOME/.palmi-mdp"`

/** Fichier de jeton dans un dossier neuf réservé à SYSTEM et aux administrateurs (Windows), refusé s'il existe. */
export const CMD_FICHIER_JETON_WINDOWS = (prompt) => `& {
  $ErrorActionPreference = 'Stop'
  $d = 'C:\\Program Files\\rmm-enrollment'
  if (Test-Path -LiteralPath $d) { throw $d }
  $token = Read-Host -Prompt "${prompt}"
  $acl = New-Object System.Security.AccessControl.DirectorySecurity
  $acl.SetSecurityDescriptorSddlForm('${SDDL_DOSSIER_PRIVE}')
  [void][System.IO.Directory]::CreateDirectory($d, $acl)
  Set-Content -LiteralPath "$d\\token" -Value $token -NoNewline
}`

/**
 * Même dépôt, sans opérateur (issue #372) : le script tourne en SYSTEM, sans session interactive, et lit le
 * jeton dans un partage réservé aux comptes d'ordinateur visés au lieu de le demander au clavier.
 */
export const CMD_FICHIER_JETON_WINDOWS_PARTAGE = (partage, vide) => `& {
  $ErrorActionPreference = 'Stop'
  $d = 'C:\\Program Files\\rmm-enrollment'
  if (Test-Path -LiteralPath $d) { throw $d }
  $token = ([string](Get-Content -Raw -LiteralPath '${partage}')).Trim()
  if (-not $token) { throw '${vide}' }
  $acl = New-Object System.Security.AccessControl.DirectorySecurity
  $acl.SetSecurityDescriptorSddlForm('${SDDL_DOSSIER_PRIVE}')
  [void][System.IO.Directory]::CreateDirectory($d, $acl)
  Set-Content -LiteralPath "$d\\token" -Value $token -NoNewline
}`

/** Fichier de jeton lisible de root seul (Linux, macOS) : créé en 0600, refusé s'il existe ; bash et zsh. */
export const CMD_FICHIER_JETON_UNIX = (prompt) => `printf '%s' '${prompt}' && IFS= read -rs RMM_TOKEN && echo && printf '%s' "$RMM_TOKEN" | sudo sh -c 'umask 077; set -C; cat > /etc/rmm-enrollment.token'; unset RMM_TOKEN`

/** Script MDM macOS (Jamf, Mosyle, Kandji…), exécuté en root : binaire universel et jeton déposés par le MDM. */
export const SCRIPT_MDM_MACOS = (lang) => `#!/bin/sh
${lang === 'en' ? '# Run as root. The MDM drops the binary and the token file (root, 0600): the token is never in the script.' : '# Exécuté en root. Le MDM dépose le binaire et le fichier du jeton (root, 0600) : jamais le jeton dans le script.'}
[ -f /Library/LaunchDaemons/fr.aidalinfo.rmm-agent.plist ] && exit 0
set -eu
SOURCE=/private/var/root/rmm-agent
SHA256='${lang === 'en' ? 'SHA256-OF-RMM-AGENT' : 'SHA256-DU-FICHIER-RMM-AGENT'}'
TOKEN=/etc/rmm-enrollment.token
DIR=
cleanup() { rm -f "$TOKEN" "$SOURCE"; [ -z "$DIR" ] || rm -rf "$DIR"; }
trap cleanup EXIT
DIR=$(mktemp -d /private/tmp/rmm-install.XXXXXXXXXX)
AGENT=$DIR/rmm-agent
cp "$SOURCE" "$AGENT"
[ "$(shasum -a 256 < "$AGENT")" = "$SHA256  -" ] || exit 1
xattr -d com.apple.quarantine "$AGENT" 2>/dev/null || true
chmod 0700 "$AGENT"
"$AGENT" install --server-url 'wss://agents.example.com/agent' --pin '${lang === 'en' ? 'FINGERPRINT' : 'EMPREINTE'}' --enrollment-token-file "$TOKEN"`

/** Import des agents depuis les releases publiques dans le catalogue de l'instance (tools/release/publish-agents.mjs --from-public). */
export const CMD_IMPORT_AGENTS = (lang) => `# ${lang === 'en' ? 'From a copy of the repository (Node 20 or later), on the instance administrator workstation.' : 'Depuis une copie du dépôt (Node 20 ou plus), sur le poste de l’administrateur de l’instance.'}
printf '%s' '${lang === 'en' ? 'API token: ' : 'Jeton API : '}' && IFS= read -rs RMM_JWT && echo && export RMM_JWT
node tools/release/publish-agents.mjs --from-public --version ${V_AGENTS} --api https://console.example.com/api/v1
unset RMM_JWT`
