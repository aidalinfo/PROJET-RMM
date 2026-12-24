// Documentation d'auto-hébergement, en français (issue #211). Chaque commande et chaque option vient de
// docs/exploitation/ (installation.md, sauvegarde.md, binaires-agent.md, agent-*.md), de
// deploy/compose/ et de la CLI `console-admin` ; la doc du dépôt reste la référence détaillée.
// Procédure de la version publiée (images publiques, telechargements.mjs), avec l'installation en une
// commande (deploy/install.sh, #209) et l'import des releases publiques des agents (#210). Ce que la
// version VERSION_SANS_NOUVEAUTES n'avait pas encore (noms d'hôte libres, commande d'import affichée par la
// console) porte la mention APRES_VERSION (« depuis la v0.17.0 »).
import { cards, prose, table } from './composants.mjs'
import {
  AMORCAGE_YAML, ajouterSuites, ANSIBLE_DEBIAN, APRES_VERSION, c, CMD_AMORCAGE, CMD_CHECK, CMD_CLONE_OUTILS, CMD_DEFENDER, CMD_DEMARRAGE, CMD_DEPOT, CMD_DOSSIER_AMORCAGE,
  CMD_EMPREINTE, CMD_ENV, CMD_FICHIER_JETON_UNIX, CMD_FICHIER_JETON_WINDOWS, CMD_FICHIER_JETON_WINDOWS_PARTAGE, CMD_IMPORT_AGENTS, CMD_INSTALL, CMD_INSTALL_TELECHARGER, CMD_JETON, CMD_JETON_API, CMD_LINUX_INSTALL, CMD_LISTE_IP, CMD_LISTE_IP_INSTANCE, CMD_MACOS_INSTALL, CMD_MAJ,
  CMD_MAJ_AVEC_SAUVEGARDE, CMD_MAJ_SANS_SAUVEGARDE, CMD_MAJ_SCRIPT,
  CMD_RESTAURER, CMD_SAUVEGARDE_CLES, CMD_SAUVEGARDER, CMD_VERIFIER, CMD_VERIFIER_SAUVEGARDE, CMD_WINDOWS, construire,
  CRON_SAUVEGARDE, ENV_IMAGES, pre, releaseLien, SCRIPT_MDM_MACOS, SCRIPT_WINDOWS, STRUCTURE_DOCS, tableauTelechargements
} from './docs-commun.mjs'
import { TAG, V_AGENTS, V_SERVEUR, VERSION_SANS_NOUVEAUTES } from './telechargements.mjs'
import { LIENS } from './textes.mjs'

const a = (href, text) => `<a href="${href}">${text}</a>`
const ext = (href, text) => `<a href="${href}" rel="noopener">${text}</a>`
const depot = (chemin, texte) => ext(`${LIENS.code}/blob/main/${chemin}`, texte)
const tel = tableauTelechargements('fr', V_AGENTS)
const TABLE_TELECHARGEMENTS = table(tel.tete, tel.lignes, tel.legende)
const jeton = 'Jeton d’enrôlement : '
const APRES = APRES_VERSION.fr
const VA = `v${VERSION_SANS_NOUVEAUTES}`

const NOTE_REFERENCE = `<p>Cette page suit la procédure de la version ${V_SERVEUR}. Le détail exhaustif (variables, cas particuliers, reprise après incident) est dans ${depot('docs/exploitation/installation.md', 'le guide d’installation du dépôt')}.</p>`

const P = {
  doc: '/documentation/',
  prerequis: '/documentation/prerequis/',
  installation: '/documentation/installation/',
  admin: '/documentation/premier-administrateur/',
  appareil: '/documentation/ajouter-un-appareil/',
  windows: '/documentation/ajouter-un-appareil/windows/',
  linux: '/documentation/ajouter-un-appareil/linux/',
  macos: '/documentation/ajouter-un-appareil/macos/',
  android: '/documentation/ajouter-un-appareil/android/',
  masse: '/documentation/deploiement-en-masse/',
  maj: '/documentation/mises-a-jour/',
  sauvegarde: '/documentation/sauvegarde-restauration/',
  depannage: '/documentation/depannage/'
}

const OBTENIR_JETON_EMPREINTE = (os) => ({
  t: 'Préparer l’adresse des agents, l’empreinte et un jeton',
  h: prose(`<p>Il faut trois choses pour enrôler un poste ${os} : l’adresse des agents (ici ${c('wss://agents.example.com/agent')}), l’empreinte du certificat du serveur et un jeton d’enrôlement. L’empreinte s’obtient sur le serveur :</p>`) +
    pre(`cd /opt/rmm/deploy/compose\n${CMD_EMPREINTE}`) +
    prose(`<p>Le jeton se crée dans la console (${c('Appareils')} › ${c('Ajouter un appareil')}, il n’est affiché qu’une fois) ou en ligne de commande, comme ${a(P.admin + '#etape-5', 'à la page précédente')}.</p>`)
})

export const DOCS_FR = {
  doc: {
    path: '/documentation/',
    crumb: 'Documentation',
    title: 'Documentation d’auto-hébergement de PALMI : installer pas à pas',
    description: 'Installer PALMI sur votre serveur avec Docker Compose : prérequis, installation, premier administrateur, agents Windows, Linux, macOS, Android, mises à jour, sauvegardes.',
    kick: 'Documentation',
    h1: 'Installer PALMI sur votre serveur, pas à pas.',
    lede: `Cette documentation mène d’un serveur Linux vierge à un parc enrôlé : prérequis, installation avec Docker Compose, premier administrateur, agents, déploiement en masse, mises à jour et sauvegardes. Elle décrit la version ${V_SERVEUR}, sans compte tiers.`,
    resume: 'Du serveur vierge au parc enrôlé : prérequis, installation, agents, mises à jour, sauvegardes.',
    ctas: [{ href: P.prerequis, text: 'Commencer par les prérequis', primary: true }, { href: LIENS.docs, text: 'Documentation du dépôt' }],
    body: construire([
      {
        kick: 'Le parcours',
        title: 'Quelles sont les étapes pour auto-héberger PALMI ?',
        html: cards([
          { icon: 'i-dns', title: '1. Prérequis', text: 'Serveur Linux, Docker, deux noms DNS, ports 80 et 443, IPv6.', href: P.prerequis },
          { icon: 'i-rocket-launch', title: '2. Installation', text: 'Une commande avec install.sh, ou à la main avec Docker Compose.', href: P.installation },
          { icon: 'i-vpn-key', title: '3. Premier administrateur', text: 'Créer l’administrateur, les organisations, les groupes et les jetons d’enrôlement.', href: P.admin },
          { icon: 'i-computer', title: '4. Ajouter un appareil', text: 'Installer l’agent sur Windows, Linux, macOS ou Android.', href: P.appareil },
          { icon: 'i-rocket-launch', title: '5. Déploiement en masse', text: 'Pousser l’agent sur un parc : GPO, Intune, Ansible, MDM macOS.', href: P.masse },
          { icon: 'i-sync', title: '6. Mises à jour', text: 'Monter la version de l’instance, puis celle des agents par campagne.', href: P.maj },
          { icon: 'i-history', title: '7. Sauvegarde et restauration', text: 'Sauvegardes chiffrées et signées, restauration sur un serveur vierge.', href: P.sauvegarde },
          { icon: 'i-policy', title: '8. Dépannage', text: 'Les erreurs réelles : certificat, empreinte, liste d’IP, agent hors ligne.', href: P.depannage }
        ], 'fr')
      },
      {
        title: `Où télécharger les agents ${V_AGENTS} ?`,
        id: 'telechargements',
        intro: 'Les images du serveur sont publiques ; les agents sont publiés en releases publiques, lisibles sans compte.',
        html: TABLE_TELECHARGEMENTS + prose(`<p>Chaque release contient un fichier ${c('SHA256SUMS')} : vérifiez l’empreinte de ce que vous téléchargez. Un agent fonctionne avec un serveur de version égale ou plus récente. Les images ${c('rmm-server')}, ${c('rmm-console')} et ${c('rmm-caddy')} se tirent du registre public, au tag ${c(TAG)} (voir ${a(P.installation, 'Installation')}).</p>`)
      },
      {
        title: 'Et pour aller plus loin ?',
        html: prose(`<p>Ces pages guident l’installation. Le dépôt public garde la référence complète : ${depot('docs/exploitation/installation.md', 'installation et exploitation')}, ${depot('docs/exploitation/sauvegarde.md', 'sauvegarde et restauration')}, ${depot('docs/exploitation/binaires-agent.md', 'binaires des agents')} et ${ext(LIENS.docs, 'toute la documentation')}. PALMI est un logiciel libre sous AGPL-3.0 : si vous préférez ne pas exploiter de serveur, voir ${a('/hebergement/', 'l’offre hébergée')}. Le libre est gratuit et illimité : les offres sont sur la page ${a('/tarifs/', 'Tarifs')}.</p>`)
      }
    ])
  },

  'doc-prerequis': {
    path: '/documentation/prerequis/',
    crumb: 'Prérequis',
    title: 'Prérequis pour auto-héberger PALMI : serveur, Docker, DNS, ports',
    description: 'Ce qu’il faut avant d’installer PALMI : serveur Linux, Docker Engine 27, deux noms DNS, ports 80 et 443, IPv6, accès sortant pour les certificats.',
    kick: 'Documentation · Étape 1',
    h1: 'Prérequis : ce qu’il faut avant d’installer.',
    lede: 'PALMI s’installe sur un serveur Linux amd64 (2 vCPU et 4 Go de mémoire pour une centaine d’agents) avec Docker Engine 27 ou plus récent et Docker Compose v2. Il faut deux noms DNS, les ports 80 et 443 en entrée et un accès HTTPS sortant.',
    resume: 'Serveur Linux, Docker, deux noms DNS, ports 80 et 443, IPv6.',
    body: construire([
      {
        title: 'De quoi a-t-on besoin sur le serveur ?',
        html: table(['Élément', 'Prérequis'], [
          ['Serveur', 'Linux, amd64 ou arm64 ; 2 vCPU et 4 Go de mémoire pour une centaine d’agents. Les images publiques sont en linux/amd64 seulement : sur arm64, il faut construire les images sur place (docker compose build, de 10 à 30 minutes).'],
          ['Logiciels', `Docker Engine 27 ou plus récent avec le greffon Compose v2, ${c('openssl')}, ${c('git')} et ${c('curl')}. Sur Debian et Ubuntu, le paquet ${c('docker.io')} de la distribution est trop ancien : installez ${c('docker-ce')} et ${c('docker-compose-plugin')} depuis le dépôt apt de Docker.`],
          ['Compte', `Un compte d’exploitation non root, membre du groupe ${c('docker')} (${c('sudo usermod -aG docker COMPTE')}, effet à la session suivante).`],
          ['Ports', 'TCP 80 et 443 ouverts en entrée (443 : console et agents ; 80 : défi ACME et redirection vers HTTPS). Rien d’autre n’est publié.'],
          ['Accès sortant', 'HTTPS vers Let’s Encrypt ou ZeroSSL pour les certificats de la console, sans compte.'],
          ['Courriel', 'Un relais SMTP, facultatif : invitations et réinitialisations de mot de passe.'],
          ['Base de données', 'PostgreSQL 17, fourni par la pile Docker Compose (base dédiée). Ne pointez pas PALMI vers une base déjà utilisée par un autre logiciel.']
        ], 'Prérequis du serveur')
      },
      {
        title: 'Quels noms DNS créer ?',
        id: 'dns',
        intro: 'Deux noms vers l’adresse publique du serveur : un pour la console, un pour les agents.',
        html: pre(`console.example.com.   A      203.0.113.10
console.example.com.   AAAA   2001:db8::10
agents.example.com.    A      203.0.113.10
agents.example.com.    AAAA   2001:db8::10`) + prose(`<p>Dans le fichier ${c('.env')}, ${c('RMM_DOMAIN=example.com')} donne ces deux noms. Le certificat de ${c('console.example.com')} est obtenu automatiquement (ACME). ${c('agents.example.com')} n’a pas de certificat public : c’est le serveur PALMI qui présente le sien, que les agents épinglent par son empreinte. Les enregistrements AAAA ne sont à créer que si le serveur a une adresse IPv6 publique.</p>`) +
          prose(`<p><strong>Noms d’hôte libres</strong>, ${APRES} : si vos noms ne sont pas ${c('console.')} et ${c('agents.')} suivis du domaine (par exemple ${c('rmm.example.com')} et ${c('rmm-agents.example.com')}), posez-les avec ${c('RMM_CONSOLE_HOST')} et ${c('RMM_AGENTS_HOST')} dans ${c('.env')}, ou avec les options ${c('--console-host')} et ${c('--agents-host')} du script d’installation. Les deux noms doivent différer : Caddy aiguille sur le nom demandé. Toutes les adresses publiques en dérivent (console, émetteur des jetons, adresse des agents, certificat des agents). En ${VA}, seuls ${c('console.DOMAINE')} et ${c('agents.DOMAINE')} sont possibles, et le script refuse les options au lieu de les ignorer.</p>`)
      },
      {
        title: 'Que faut-il savoir sur l’IPv6 ?',
        id: 'ipv6',
        html: prose(`<p>La pile est en double pile (IPv4 et IPv6). Pour que les clients IPv6 gardent leur adresse réelle (liste d’IP, journaux, audit), Docker doit gérer l’IPv6 par ${c('ip6tables')}, actif par défaut depuis Docker Engine 27. Pour une installation à la main sur Docker Engine 25 ou 26 (le script d’installation exige la version 27), activez ${c('"ip6tables": true')} avec ${c('"experimental": true')} dans ${c('/etc/docker/daemon.json')}, ou publiez en IPv4 seul : ne créez alors pas d’enregistrement AAAA et posez dans ${c('.env')} :</p>`) +
          pre('RMM_HTTP_PORT=0.0.0.0:80\nRMM_HTTPS_PORT=0.0.0.0:443') +
          prose(`<p>Sur un hôte où le réseau en double pile ne se crée pas (IPv6 désactivé dans le noyau), la surcharge ${c('docker-compose.ipv4.yml')} remet tout en IPv4 : ${c('COMPOSE_FILE=docker-compose.yml:docker-compose.ipv4.yml')} dans ${c('.env')}. Détails : ${depot('docs/exploitation/installation.md', 'guide du dépôt, § 3.1')}.</p>`)
      }
    ])
  },

  'doc-installation': {
    path: '/documentation/installation/',
    crumb: 'Installation',
    title: `Installer PALMI en une commande avec Docker (images publiques ${TAG})`,
    description: `Installer PALMI sur un serveur Linux avec le script install.sh depuis les images publiques ${TAG} : prérequis, domaine, premier administrateur, vérification de santé.`,
    kick: 'Documentation · Étape 2',
    h1: 'Installer PALMI en une commande.',
    lede: `Le script install.sh tire les images publiques ${TAG} de PALMI, démarre PostgreSQL, le serveur, la console et le proxy Caddy, puis crée le premier administrateur. Quatre étapes en ligne de commande, sans interface graphique et sans secret en argument.`,
    resume: 'Télécharger install.sh, le lancer avec votre domaine, noter l’empreinte, vérifier la santé.',
    ctas: [{ href: LIENS.code, text: 'Voir le code source sur GitHub', primary: true, icon: 'i-github' }, { href: '/documentation/prerequis/', text: 'Prérequis' }],
    body: construire([
      {
        title: 'Avant de déployer',
        id: 'avant-de-deployer',
        html: prose(`<p>Avant tout déploiement, évaluez les risques liés aux privilèges d’administration de PALMI. Limitez l’accès à la console et aux comptes autorisés, protégez les identifiants, prévoyez des sauvegardes et testez leur restauration. Consultez la ${ext(LIENS.securite, 'politique de sécurité')} pour les versions prises en charge et les alertes ; testez les mises à jour dans votre environnement avant de les appliquer selon vos procédures.</p>`)
      },
      {
        title: 'Comment installer la pile ?',
        id: 'procedure',
        intro: 'Sur un serveur Linux amd64 neuf (Debian ou Ubuntu), une fois les prérequis remplis : deux noms DNS pointent déjà sur le serveur.',
        steps: [
          {
            t: 'Télécharger et lire le script',
            h: prose(`<p>Le script ${c('install.sh')} est dans le dépôt public. Lisez-le avant de le lancer avec les droits root.</p>`) + pre(CMD_INSTALL_TELECHARGER('fr'))
          },
          {
            t: 'Lancer l’installation',
            h: pre(CMD_INSTALL) + prose(`<p>Le script vérifie les prérequis (version de Docker, architecture, ports 80 et 443 libres, DNS des deux noms en simple avertissement), récupère les fichiers de déploiement au tag de la dernière version dans ${c('/opt/rmm')}, écrit ${c('.env')} en 0600 (secrets générés, jamais affichés, trois images publiques au tag choisi), tire les images et démarre la pile sans rien construire. Il crée ensuite le premier administrateur, l’organisation interne et un jeton d’enrôlement par la CLI d’amorçage. Le mot de passe de l’administrateur est saisi deux fois sans écho au terminal : jamais en argument. Par défaut, le script installe la dernière version publiée. D’autres noms d’hôte que ${c('console.')} et ${c('agents.')} suivis du domaine se donnent avec ${c('--console-host')} et ${c('--agents-host')}, ${APRES} (voir ${a(P.prerequis + '#dns', 'prérequis')}).</p>`)
          },
          {
            t: 'Noter l’adresse et l’empreinte',
            h: prose(`<p>À la fin, le script affiche l’adresse de la console, l’adresse du plan agent et l’<strong>empreinte à épingler</strong> (${c('--pin')}) : notez-la, c’est la valeur ${c('--pin')} de tous les agents. Connectez-vous à la console avec l’adresse et le mot de passe de l’administrateur. Le jeton d’enrôlement de l’organisation interne est dans ${c('/opt/rmm/deploy/compose/amorcage/')} (fichier ${c('jeton-interne-postes')}, groupe « Postes », valable 7 jours pour 50 postes). Avant d’ajouter un appareil depuis la console, remplissez son catalogue d’agents : une commande ${a(P.maj + '#agents', 'importe les releases publiques')}.</p>`)
          },
          {
            t: 'Vérifier la santé de l’installation',
            h: pre(CMD_CHECK) + prose(`<p>${c('check')} contrôle les conteneurs, les images en service, le DNS des deux noms, le HTTPS de la console (200, redirection ou 403 hors liste d’IP), le passage TCP des agents, en local puis par le nom public (l’empreinte vue doit être celle à épingler), et l’échéance du certificat de la console. Il répond avec le code 1 si un point échoue : la page ${a(P.depannage, 'dépannage')} traite les cas courants. Le script est aussi dans le dépôt de l’instance ${APRES} : ${c('sudo sh /opt/rmm/deploy/install.sh check')} marche de n’importe quel dossier. Une instance installée en ${VA} n’a que la copie téléchargée : gardez-la, elle sert aussi aux ${a(P.maj, 'mises à jour')}.</p>`)
          }
        ]
      },
      {
        title: 'Quelles options accepte le script ?',
        id: 'options',
        html: table(['Option', 'Effet'], [
          [c('--domain DOMAINE'), 'domaine de l’instance : noms console.DOMAINE et agents.DOMAINE'],
          [c('--console-host NOM') + ' ' + c('--agents-host NOM'), `autres noms d’hôte (deux noms différents), par exemple rmm.example.com et rmm-agents.example.com ; ${APRES} seulement : en ${VA}, le script refuse ces options`],
          [c('--admin-email ADRESSE'), 'adresse du premier administrateur ; ' + c('--admin-name') + ' et ' + c('--organisation') + ' pour son nom et celui de l’organisation interne'],
          [c('--admin-password-file F'), 'mot de passe dans un fichier en 0600 ; sans terminal ou avec ' + c('--yes') + ', il est généré dans ' + c('amorcage/mot-de-passe-admin') + ' (à mettre en lieu sûr puis supprimer)'],
          [c('--version X.Y.Z'), 'version à installer (par défaut : le dernier tag publié)'],
          [c('--dir DIR'), 'dossier d’installation (défaut ' + c('/opt/rmm') + ')'],
          [c('--lang fr|en'), 'langue des messages : anglais sauf si la locale (' + c('LC_ALL') + ', ' + c('LANG') + ') commence par ' + c('fr') + ' ; les codes de sortie sont les mêmes'],
          [c('--yes'), 'aucune question : pour l’automatisation'],
          [c('--construire'), 'construit les images sur place au lieu de tirer les images publiques, seul moyen sur un serveur arm64 (de 10 à 30 minutes)'],
          [c('check'), 'santé de bout en bout (code 1 si un point échoue)'],
          [c('update --version X.Y.Z'), `mise à jour, voir ${a(P.maj, 'Mises à jour')} ; ${c('--sans-sauvegarde')} lève l’exigence d’une sauvegarde récente`]
        ], 'Options de install.sh') + prose(`<p>Le script est relançable : il ne refait que ce qui manque, et refuse de changer en silence un domaine ou un nom déjà posé, ainsi qu’un dossier non vide qui n’est pas une installation. Codes de sortie : 0 succès, 1 échec, 2 commande mal formée, 3 prérequis manquant, 5 refus. ${c('sh install.sh --help')} liste tout.</p>`)
      },
      {
        title: 'Peut-on installer à la main ?',
        id: 'a-la-main',
        html: prose(`<p>Oui : le script automatise ces commandes, qui restent la référence pour un cas particulier ou un diagnostic. Récupérez le dépôt au tag de la version, créez le fichier ${c('.env')}, désignez les images publiques puis démarrez la pile. Ne lancez pas ${c('docker compose build')} dans cette configuration : il reconstruirait les images sur place sous le nom des images publiques.</p>`) +
          pre(CMD_DEPOT(LIENS.code)) + pre(CMD_ENV) + pre(`RMM_DOMAIN=example.com\n${ENV_IMAGES}`) + pre(CMD_DEMARRAGE) +
          prose(`<p>Laissez ${c('RMM_CONSOLE_ALLOWED_CIDRS')} vide tant que vous n’avez pas vérifié votre adresse publique (liste d’IP, voir ${a(P.depannage, 'dépannage')}) ; renseignez les variables ${c('SMTP_*')} pour envoyer des courriels ; ${c('RMM_CONSOLE_HOST')} et ${c('RMM_AGENTS_HOST')} pour d’autres noms d’hôte, ${APRES}. Les secrets ne vont que dans ${c('.env')}. Le premier administrateur se crée alors comme à l’${a(P.admin, 'étape suivante')}. Vérifications :</p>`) + pre(CMD_VERIFIER) +
          prose(`<p>La première commande doit répondre ${c('200')} (ou ${c('403')} hors liste d’IP), la deuxième ${c('200')}. La troisième affiche l’empreinte du certificat des agents : la valeur ${c('--pin')}.</p>`)
      },
      {
        title: 'Quels services tournent ensuite ?',
        html: table(['Service', 'Rôle'], [
          [c('db'), 'PostgreSQL 17, volume de données de la base'],
          [c('rmm-server'), 'écouteurs des agents (TLS du serveur, épinglé) et de l’API de la console ; volumes du matériel cryptographique et du dépôt de paquets'],
          [c('console-migrate'), 'migration des tables de la console, une fois avant la console, puis s’arrête'],
          [c('console'), 'la console web'],
          [c('caddy'), 'proxy inverse : 80 et 443 seuls publiés, certificat ACME de la console, passage TCP vers les agents'],
          [c('console-admin'), 'CLI d’amorçage et d’administration, lancée à la demande avec docker compose run']
        ], 'Services de la pile') + prose(NOTE_REFERENCE)
      }
    ])
  },

  'doc-admin': {
    path: '/documentation/premier-administrateur/',
    crumb: 'Premier administrateur',
    title: 'Créer le premier administrateur, les organisations et les jetons PALMI',
    description: 'Créer le premier administrateur, l’organisation interne, les organisations clientes, les groupes et les jetons d’enrôlement avec la commande console-admin bootstrap.',
    kick: 'Documentation · Étape 3',
    h1: 'Créer l’administrateur, les organisations et les jetons.',
    lede: 'Une instance neuve n’a aucun compte et pas d’inscription libre. Une seule commande, console-admin bootstrap, crée le premier administrateur, l’organisation interne, les organisations clientes, leurs groupes et les jetons d’enrôlement.',
    resume: 'La commande console-admin bootstrap, idempotente, sans mot de passe en argument.',
    body: construire([
      {
        title: 'Comment créer le premier administrateur ?',
        id: 'procedure',
        intro: 'La commande lit un fichier déclaratif, ne crée que ce qui manque et peut être relancée à volonté. Si vous avez installé avec install.sh, le premier administrateur, l’organisation interne et un jeton existent déjà : utilisez cette page pour les organisations clientes et les jetons suivants.',
        steps: [
          {
            t: 'Vérifier que le serveur est prêt',
            h: pre('cd /opt/rmm/deploy/compose\ndocker compose exec caddy wget -qO- http://rmm-server:8080/readyz') + prose('<p>La commande doit répondre. Sinon l’amorçage s’arrête sans rien écrire (« schéma rmm absent ou incomplet ») : attendez la fin des migrations de rmm-server.</p>')
          },
          {
            t: 'Préparer le dossier et le fichier d’amorçage',
            h: prose(`<p>Le dossier ${c('amorcage')} est monté dans le conteneur. Créez-le avant toute commande ${c('console-admin')}, sinon Docker refuse de démarrer le conteneur.</p>`) + pre(CMD_DOSSIER_AMORCAGE) +
              prose(`<p>Exemple minimal, à adapter (le ${c('slug')} : minuscules, chiffres et tirets). Le fichier ne contient aucun mot de passe, seulement sa source :</p>`) + pre(AMORCAGE_YAML) +
              prose(`<p>Sources de mot de passe : ${c('from: stdin')} (une seule par exécution), ${c('from: file')} avec ${c('path')} (fichier existant en 0600) ou ${c('from: generate')} avec ${c('path')} (32 caractères écrits dans un nouveau fichier 0600). 12 caractères au moins.</p>`)
          },
          {
            t: 'Lancer l’amorçage',
            h: pre(CMD_AMORCAGE) + prose(`<p>${c('read -rs')} lit le mot de passe sans l’afficher, ${c('printf')} le transmet par l’entrée standard (jamais en argument), ${c('--user')} fait tourner la CLI sous votre compte pour qu’elle écrive ses fichiers à votre nom. Premier passage : une ligne ${c('créé')} par élément et « Amorçage terminé : 6 élément(s) créé(s) ». Relancée, elle affiche ${c('existait')} partout. Code de sortie 0 si tout est en place, 1 si une étape a échoué (relancer reprend où elle s’est arrêtée), 2 pour une commande mal formée.</p>`)
          },
          {
            t: 'Se connecter et activer la double authentification',
            h: prose(`<p>Ouvrez ${c('https://console.example.com')}, connectez-vous avec l’adresse et le mot de passe de l’administrateur, puis activez la double authentification (Paramètres › Sécurité). Ajoutez les membres suivants par invitation depuis la console (SMTP requis) ou avec ${c('org add-member')}. Supprimez les fichiers de mots de passe générés une fois transmis : le dossier ${c('amorcage')} n’est pas sauvegardé.</p>`)
          },
          {
            t: 'Récupérer ou créer un jeton d’enrôlement',
            h: prose(`<p>Les jetons demandés dans le fichier sont écrits dans ${c('amorcage/jeton-…')} (la base n’en garde que l’empreinte : un jeton perdu ne se relit pas). Pour en créer un autre, par exemple pour 50 postes pendant 7 jours :</p>`) +
              pre(CMD_JETON('cabinet-dupont', 'Postes', 'Déploiement agence Paris', 'jeton-agence-paris', 50)) +
              prose(`<p>Sans ${c('--output')}, le jeton est affiché une seule fois sur la sortie standard. Durée de 1 à 30 jours, 1 à 10 000 usages (un usage par poste). Révocation : ${c('enrollment revoke --org cabinet-dupont --id IDENTIFIANT')}.</p>`)
          }
        ]
      },
      {
        title: 'Quelles commandes console-admin sont disponibles ?',
        id: 'commandes',
        html: table(['Commande', 'Effet'], [
          [c('admin create --email … --name … --generate-password /amorcage/mdp-nom'), 'un autre administrateur de l’instance'],
          [c('org create --slug … --name … --owner …'), 'une organisation (le propriétaire est un compte existant)'],
          [c('org list'), 'les organisations de l’instance'],
          [c('org add-member --org … --email … --role technician'), 'ajoute un membre : owner, admin, technician ou viewer'],
          [c('group create --org … --name … --consent prompt|notify|none'), 'un groupe de machines et son mode de consentement à la prise en main'],
          [c('enrollment create|list|revoke --org …'), 'créer, lister ou révoquer des jetons d’enrôlement'],
          [c('ip-allowlist list|add|remove|clear --org …'), 'liste d’IP d’une organisation']
        ], 'Commandes de console-admin') + prose(`<p>Préfixe : ${c('docker compose run --rm --user "$(id -u):$(id -g)" console-admin')}. Ajoutez ${c('-T')} quand un secret arrive sur l’entrée standard. ${c('console-admin --help')} liste tout.</p>`)
      }
    ])
  },

  'doc-appareil': {
    path: '/documentation/ajouter-un-appareil/',
    crumb: 'Ajouter un appareil',
    title: 'Ajouter un appareil à PALMI : Windows, Linux, macOS, Android',
    description: 'Installer l’agent PALMI sur Windows, Linux (deb, rpm), macOS ou Android : ce qu’il faut préparer (adresse, empreinte, jeton) et où télécharger l’agent.',
    kick: 'Documentation · Étape 4',
    h1: 'Ajouter un appareil à votre parc.',
    lede: 'Installer l’agent PALMI demande trois choses : l’adresse des agents, l’empreinte du certificat du serveur et un jeton d’enrôlement. Une fois enrôlé, l’appareil apparaît dans la console, dans le groupe du jeton. Choisissez le système.',
    resume: 'Adresse, empreinte et jeton, puis l’agent Windows, Linux, macOS ou Android.',
    body: construire([
      {
        title: 'Quel système installer ?',
        html: cards([
          { icon: 'i-computer', title: 'Windows', text: 'Windows 10 et 11, Windows Server (x64), Windows 11 ARM64 : service SYSTEM.', href: P.windows },
          { icon: 'i-terminal', title: 'Linux', text: 'Paquets .deb (Debian, Ubuntu) et .rpm (Rocky, AlmaLinux, Fedora), x86_64 et aarch64.', href: P.linux },
          { icon: 'i-computer', title: 'macOS', text: 'Apple Silicon et Intel : binaire universel, démon launchd, autorisations à accorder.', href: P.macos },
          { icon: 'i-screen-share', title: 'Android', text: 'Application myIT Agent en assistance accompagnée, enrôlée par QR code.', href: P.android }
        ], 'fr', { two: true })
      },
      {
        title: 'Que faut-il préparer avant d’installer un agent ?',
        id: 'preparer',
        html: table(['Élément', 'Où le trouver'], [
          ['Adresse des agents', `${c('wss://agents.example.com/agent')} : ${c('agents.')} suivi de votre domaine, ou le nom posé par ${c('RMM_AGENTS_HOST')} (${APRES}). Affichée par le script d’installation et par la console (API ${c('GET /api/v1/enrollment/install-info')}).`],
          ['Empreinte du certificat', `Sur le serveur : ${c(CMD_EMPREINTE)} (hexadécimal, minuscules). C’est la valeur ${c('--pin')}.`],
          ['Jeton d’enrôlement', `Console : ${c('Appareils')} › ${c('Ajouter un appareil')} (affiché une seule fois) ; ou ${c('console-admin enrollment create')}, voir ${a(P.admin, 'l’étape 3')}. Un usage par poste.`],
          ['Réseau du poste', 'Sortie TCP 443 vers l’adresse des agents. L’agent n’ouvre aucun port en écoute.'],
          ['Droits sur le poste', 'Administrateur (Windows), sudo (Linux et macOS).']
        ], 'À préparer')
      },
      {
        title: 'Où télécharger les agents ?',
        id: 'telechargements',
        intro: `Releases publiques des agents ${V_AGENTS}, lisibles sans compte.`,
        html: TABLE_TELECHARGEMENTS + prose(`<p>La fenêtre ${c('Ajouter un appareil')} de la console propose aussi le téléchargement, à une condition : que le catalogue de l’instance contienne l’agent pour ce système. Sur une instance neuve il est vide, et l’administrateur de l’instance l’importe en une commande depuis les releases publiques (voir ${a(P.maj + '#agents', 'mises à jour')}) ; ${APRES}, la console affiche cette commande tant que le catalogue est vide. Sinon, téléchargez depuis la release et installez avec les commandes des pages ci-dessus. Le jeton ne s’écrit jamais en argument d’une commande : il se lit au clavier ou dans un fichier.</p>`)
      }
    ])
  },

  'doc-windows': {
    path: '/documentation/ajouter-un-appareil/windows/',
    crumb: 'Windows',
    title: 'Installer l’agent PALMI sur Windows (10, 11, Server)',
    description: 'Installer l’agent PALMI sur Windows 10, 11 ou Server : télécharger rmm-agent.exe, vérifier son empreinte SHA-256 et lancer rmm-agent.exe install dans PowerShell.',
    kick: 'Documentation · Ajouter un appareil',
    h1: 'Installer l’agent sur Windows.',
    lede: 'L’agent Windows est un seul fichier, rmm-agent.exe, qui se copie dans C:\\Program Files\\rmm et s’enregistre comme service Windows à démarrage automatique. L’installation se lance dans PowerShell en administrateur, avec le jeton lu au clavier.',
    resume: 'rmm-agent.exe install dans PowerShell en administrateur, jeton lu au clavier.',
    body: construire([
      {
        title: 'Comment installer l’agent sur un poste Windows ?',
        id: 'procedure',
        intro: 'Windows 10 et 11 ou Windows Server en x64 ; Windows 11 en ARM64. Un compte administrateur sur le poste.',
        steps: [
          OBTENIR_JETON_EMPREINTE('Windows'),
          {
            t: 'Télécharger l’agent et vérifier son empreinte',
            h: prose(`<p>Téléchargez ${c('rmm-agent.exe')} et ${c('SHA256SUMS')} depuis la release ${releaseLien('windows-x64', `Windows x64 ${V_AGENTS}`)} ou ${releaseLien('windows-arm64', `Windows ARM64 ${V_AGENTS}`)}. Dans PowerShell, dans le dossier du fichier, le résultat doit être identique à la ligne ${c('rmm-agent.exe')} de ${c('SHA256SUMS')} :</p>`) +
              pre('(Get-FileHash .\\rmm-agent.exe -Algorithm SHA256).Hash.ToLower()\nSelect-String rmm-agent.exe .\\SHA256SUMS') +
              prose('<p>S’il diffère, n’installez pas ce fichier.</p>')
          },
          {
            t: 'Installer dans PowerShell en administrateur',
            h: prose(`<p>Ouvrez PowerShell en administrateur, placez-vous dans le dossier du fichier, remplacez ${c('EMPREINTE')} et l’adresse par les vôtres, puis collez le jeton quand il est demandé :</p>`) + pre(CMD_WINDOWS(jeton))
          },
          {
            t: 'Vérifier',
            h: pre('Get-Service rmm-agent\nGet-Content C:\\ProgramData\\rmm\\logs\\agent.log -Tail 50') + prose(`<p>Le poste apparaît dans ${c('Appareils')} au bout de quelques secondes, dans le groupe du jeton.</p>`)
          }
        ]
      },
      {
        title: 'Windows ou l’antivirus signale le fichier : que faire ?',
        id: 'avertissement',
        html: prose(`<p>Un fichier téléchargé par un navigateur porte la marque d’origine Internet (Mark-of-the-Web) : SmartScreen peut afficher un avertissement. Après avoir vérifié l’empreinte (étape 2), vous pouvez lever la marque avec ${c('Unblock-File -Path .\\rmm-agent.exe')}. Un agent de prise en main à distance est signalé par les moteurs heuristiques ; posez les exclusions de votre antivirus avant l’installation. Pour Microsoft Defender, dans PowerShell en administrateur :</p>`) + pre(CMD_DEFENDER) + prose(`<p>Sur un parc géré, ces exclusions se posent par GPO ou par Intune. Désinstaller : ${c('& \'C:\\Program Files\\rmm\\rmm-agent.exe\' uninstall')} (ajoutez ${c('--purge')} pour effacer aussi l’identité du poste).</p>`)
      }
    ])
  },

  'doc-linux': {
    path: '/documentation/ajouter-un-appareil/linux/',
    crumb: 'Linux',
    title: 'Installer l’agent PALMI sur Linux (paquets deb et rpm)',
    description: 'Installer l’agent PALMI sur Debian, Ubuntu, Rocky, AlmaLinux ou Fedora : télécharger le paquet deb ou rpm, vérifier le SHA-256 et lancer rmm-agent install.',
    kick: 'Documentation · Ajouter un appareil',
    h1: 'Installer l’agent sur Linux.',
    lede: 'L’agent Linux est un paquet .deb (Debian, Ubuntu) ou .rpm (Rocky Linux, AlmaLinux, Fedora), en x86_64 et aarch64, avec systemd. Le paquet pose le binaire et l’unité systemd ; rmm-agent install enregistre le serveur et le jeton, puis démarre le service.',
    resume: 'Paquet .deb ou .rpm, puis sudo rmm-agent install avec le jeton sur l’entrée standard.',
    body: construire([
      {
        title: 'Quelles distributions sont prises en charge ?',
        html: table(['Distribution', 'Versions', 'Paquet'], [
          ['Debian', '12 et 13', '.deb'],
          ['Ubuntu LTS', '24.04 et 26.04', '.deb'],
          ['Rocky Linux, AlmaLinux', '9', '.rpm'],
          ['Fedora', '44 et 45', '.rpm']
        ], 'Distributions Linux prises en charge') + prose('<p>En x86_64 (amd64) et aarch64 (arm64), avec systemd. Ailleurs, l’agent peut démarrer mais rien n’est testé ni garanti.</p>')
      },
      {
        title: 'Comment installer l’agent sur un poste Linux ?',
        id: 'procedure',
        steps: [
          OBTENIR_JETON_EMPREINTE('Linux'),
          {
            t: 'Télécharger le paquet et vérifier son empreinte',
            h: prose(`<p>Depuis la release ${releaseLien('linux-paquets', `Linux ${V_AGENTS}`)}, ne téléchargez que le paquet de votre architecture, plus ${c('SHA256SUMS')}, puis dans le même dossier :</p>`) + pre('sha256sum --ignore-missing -c SHA256SUMS')
          },
          {
            t: 'Installer le paquet',
            h: pre('# Debian, Ubuntu\nsudo apt-get install -y ./rmm-agent_*.deb\n# Rocky, AlmaLinux, Fedora\nsudo dnf install -y ./rmm-agent-*.rpm') +
              prose(`<p>Le paquet installe ${c('/usr/bin/rmm-agent')} et l’unité ${c('rmm-agent.service')} sans l’activer : il manque encore le serveur, l’empreinte et le jeton.</p>`)
          },
          {
            t: 'Enrôler le poste',
            h: prose(`<p>Remplacez ${c('EMPREINTE')} et l’adresse. Le jeton est lu sans écho puis transmis sur l’entrée standard :</p>`) + pre(CMD_LINUX_INSTALL(jeton)) +
              prose(`<p>${c('install')} écrit ${c('/etc/rmm-agent/agent.toml')} (0600, root), puis active et démarre le service. Au premier démarrage, l’agent génère sa clé sur le poste.</p>`)
          },
          {
            t: 'Vérifier',
            h: pre('systemctl status rmm-agent\njournalctl -u rmm-agent -f') + prose(`<p>Le poste apparaît dans ${c('Appareils')} au bout de quelques secondes. Désinstaller : ${c('sudo rmm-agent uninstall')} (ou ${c('sudo apt-get purge rmm-agent')}, ${c('sudo dnf remove rmm-agent')}).</p>`)
          }
        ]
      }
    ])
  },

  'doc-macos': {
    path: '/documentation/ajouter-un-appareil/macos/',
    crumb: 'macOS',
    title: 'Installer l’agent PALMI sur macOS (Apple Silicon et Intel)',
    description: 'Installer l’agent PALMI sur un Mac : télécharger l’archive, vérifier le SHA-256, lancer install.sh, puis accorder les autorisations de prise en main.',
    kick: 'Documentation · Ajouter un appareil',
    h1: 'Installer l’agent sur macOS.',
    lede: 'L’agent macOS est un binaire universel pour Apple Silicon et Intel, livré dans une archive avec son script install.sh. Il se copie dans le système, se charge comme démon launchd, puis demande des autorisations de macOS, accordées à la main sur chaque Mac.',
    resume: 'Archive et install.sh, démon launchd, autorisations macOS à accorder sur chaque Mac.',
    body: construire([
      {
        title: 'Comment installer l’agent sur un Mac ?',
        id: 'procedure',
        intro: 'Les deux dernières versions majeures de macOS, un compte administrateur sur le Mac.',
        steps: [
          OBTENIR_JETON_EMPREINTE('macOS'),
          {
            t: 'Télécharger l’archive et vérifier son empreinte',
            h: prose(`<p>Depuis la release ${releaseLien('macos', `macOS ${V_AGENTS}`)}, téléchargez l’archive ${c('.tar.gz')} et ${c('SHA256SUMS')}. Dans le Terminal, le résultat doit être identique à la ligne de l’archive dans ${c('SHA256SUMS')} :</p>`) + pre('shasum -a 256 rmm-agent-macos-*.tar.gz\ngrep tar.gz SHA256SUMS')
          },
          {
            t: 'Décompresser et installer',
            h: prose(`<p>${c('install.sh')} retire l’attribut de quarantaine du binaire vérifié (macOS avertit à l’ouverture d’un fichier téléchargé : ne désactivez jamais Gatekeeper), puis lance ${c('rmm-agent install')}. Remplacez ${c('EMPREINTE')} et l’adresse :</p>`) + pre('tar -xzf rmm-agent-macos-*.tar.gz\ncd rmm-agent-macos-*/') + pre(CMD_MACOS_INSTALL(jeton)) +
              prose(`<p>L’agent se copie dans ${c('/Library/Application Support/rmm-agent')} et démarre comme service du système.</p>`)
          },
          {
            t: 'Accorder l’accès complet au disque',
            h: prose(`<p>Sans cette autorisation, les commandes et le terminal lancés depuis la console reçoivent « Operation not permitted » sur les dossiers protégés. Dans Réglages Système › Confidentialité et sécurité › Accès complet au disque, cliquez sur +, tapez ⇧⌘G, saisissez ${c('/Library/Application Support/rmm-agent/bin/rmm-agent')}, ajoutez le fichier et activez l’interrupteur.</p>`)
          },
          {
            t: 'Vérifier',
            h: pre('sudo launchctl print system/fr.aidalinfo.rmm-agent | head -20\ntail -f "/Library/Logs/rmm-agent/agent.log"') + prose(`<p>Le Mac apparaît dans ${c('Appareils')} au bout de quelques secondes.</p>`)
          }
        ]
      },
      {
        title: 'Que faut-il autoriser pour la prise en main de l’écran ?',
        html: prose(`<p>« Prendre la main » demande une session ouverte sur le Mac et deux autorisations accordées au fichier ${c('/Library/Application Support/rmm-agent/bin/rmm-agent')} : Enregistrement de l’écran et de l’audio du système, puis Accessibilité. Chaque tentative depuis la console signale l’autorisation qui manque : comptez deux tentatives avant la première prise en main réussie. La lecture des journaux d’événements et les correctifs sont propres à Windows.</p>`)
      }
    ])
  },

  'doc-android': {
    path: '/documentation/ajouter-un-appareil/android/',
    crumb: 'Android',
    title: 'Installer l’agent PALMI sur Android (APK, QR code)',
    description: 'Installer l’application myIT Agent sur Android 10 ou plus : télécharger l’APK, l’installer, scanner le QR code d’enrôlement et accorder les autorisations.',
    kick: 'Documentation · Ajouter un appareil',
    h1: 'Installer l’agent sur Android.',
    lede: 'L’application myIT Agent s’installe depuis un fichier APK, hors du Play Store, sur Android 10 ou plus récent. Elle s’enrôle en scannant un QR code de la console et sert à l’assistance accompagnée : l’utilisateur accepte chaque prise en main.',
    resume: 'APK universel, enrôlement par QR code, assistance accompagnée.',
    body: construire([
      {
        title: 'Comment installer l’agent sur un téléphone ou une tablette ?',
        id: 'procedure',
        intro: 'Les commandes, le terminal, le transfert de fichiers et les scripts ne sont pas proposés sur Android.',
        steps: [
          {
            t: 'Télécharger l’APK',
            h: prose(`<p>Téléchargez l’APK universel depuis la release ${releaseLien('android', `Android ${V_AGENTS}`)} (avec ${c('SHA256SUMS')} pour contrôler le fichier), ou activez la page de téléchargement de l’organisation dans la console (Paramètres › Politiques de sécurité), un lien permanent à envoyer à l’utilisateur.</p>`)
          },
          {
            t: 'Installer l’application',
            h: prose('<p>Ouvrez le fichier sur le téléphone. Android demande d’autoriser l’installation depuis cette source (« Applications inconnues »), puis Play Protect peut afficher un avertissement : « Plus de détails » › « Installer quand même ». L’application s’appelle myIT Agent.</p>')
          },
          {
            t: 'Autoriser les paramètres restreints',
            h: prose('<p>Une application installée depuis un fichier ne peut pas activer l’accessibilité tant que l’utilisateur ne l’a pas permis : Paramètres › Applications › myIT Agent › menu ⋮ › « Autoriser les paramètres restreints ». L’application affiche aussi un écran qui mène au bon réglage.</p>')
          },
          {
            t: 'Créer le jeton et afficher le QR code',
            h: prose(`<p>Dans la console : ${c('Appareils')} › ${c('Jetons d’enrôlement')} › ${c('Ajouter un téléphone Android')}. Choisissez le groupe, la durée et le nombre d’usages. Le QR code d’enrôlement contient le jeton et n’est affiché qu’une fois : ne le diffusez pas.</p>`)
          },
          {
            t: 'Relier le téléphone',
            h: prose(`<p>Dans l’application, touchez Scanner le QR code (pas l’appareil photo du téléphone), cadrez le QR code, vérifiez le lien puis touchez Relier. Sans caméra : collez le lien d’enrôlement, ou utilisez la saisie détaillée (adresse du serveur ${c('wss://…')}, empreinte du certificat, jeton).</p>`)
          },
          {
            t: 'Accorder les autorisations',
            h: prose('<p>L’écran Autorisations liste ce qui reste à activer : notifications, demandes en plein écran et, pour que le technicien puisse toucher l’écran, le service d’accessibilité. Le téléphone apparaît dans Appareils avec son inventaire (modèle, version d’Android, batterie, réseau, stockage).</p>')
          }
        ]
      }
    ])
  },

  'doc-masse': {
    path: '/documentation/deploiement-en-masse/',
    crumb: 'Déploiement en masse',
    title: 'Déployer l’agent PALMI en masse : GPO, Intune, Ansible, MDM macOS',
    description: 'Déployer l’agent PALMI sur un parc : jeton à usages multiples, script de démarrage GPO ou Intune, playbook Ansible pour Linux et limites du déploiement macOS par MDM.',
    kick: 'Documentation · Déploiement en masse',
    h1: 'Déployer l’agent sur tout un parc.',
    lede: 'Le déploiement en masse repose sur trois briques de l’agent : un jeton d’enrôlement à plusieurs usages, l’option --enrollment-token-file qui lit ce jeton dans un fichier, et une installation lancée en SYSTEM ou en root. Voici ce que cela donne avec une GPO, Intune ou Ansible.',
    resume: 'Jeton multi-usages, installation non interactive : GPO, Intune, Ansible ; limites sur macOS.',
    body: construire([
      {
        title: 'Comment déployer l’agent sur plusieurs postes ?',
        id: 'procedure',
        intro: 'Les recettes ci-dessous assemblent les commandes documentées de l’agent : essayez-les sur un poste pilote avant le déploiement.',
        steps: [
          {
            t: 'Créer un jeton pour le lot',
            h: pre(CMD_JETON('cabinet-dupont', 'Postes', 'Déploiement agence Paris', 'jeton-agence-paris', 50)) + prose(`<p>Un usage est consommé par poste enrôlé : fixez ${c('--max-uses')} au nombre de postes du lot et une durée courte (${c('--valid-days')}, 30 jours au plus). Le jeton est un secret : la base n’en garde que l’empreinte.</p>`)
          },
          {
            t: 'Héberger l’agent et le jeton',
            h: prose(`<p>Téléchargez l’agent depuis les ${a(P.appareil + '#telechargements', 'releases publiques')} et vérifiez son empreinte (${c('SHA256SUMS')}), ou remplissez d’abord le catalogue de l’instance par l’${a(P.maj + '#agents', 'import des releases publiques')} : la fenêtre ${c('Ajouter un appareil')} propose alors le téléchargement et, ${APRES}, une variante « Déploiement scripté (sans saisie) » de la commande, avec l’adresse et l’empreinte de votre instance. Référence détaillée : ${depot('docs/exploitation/deploiement-en-masse.md', 'déploiement en masse')}. Placez le fichier de l’agent et celui du jeton là où les postes les lisent (partage, paquet Intune, serveur d’automatisation) avec des droits de lecture limités aux postes concernés : le jeton ne doit pas être lisible de tous.</p>`)
          },
          {
            t: 'Lancer l’installation sur chaque poste',
            h: prose(`<p>La commande est celle des pages par système, avec ${c('--enrollment-token-file')} suivi du chemin du fichier au lieu de ${c('-')}. Elle doit tourner en SYSTEM (Windows) ou en root (Linux, macOS). N’utilisez jamais un dossier où tout compte peut créer un fichier (${c('C:\\ProgramData')}, ${c('C:\\Windows\\Temp')}, ${c('/tmp')}) : un compte du poste pourrait y préparer le fichier d’avance et relire ou remplacer le jeton. Les commandes ci-dessous créent l’emplacement avec ses droits définitifs et refusent un emplacement déjà présent ; supprimez le jeton après l’installation. Sous Windows (Windows PowerShell 5.1 en administrateur), SYSTEM et les administrateurs seuls :</p>`) + pre(CMD_FICHIER_JETON_WINDOWS(jeton)) +
              prose('<p>Sans personne devant le poste (Intune, PDQ, SCCM : le script tourne en SYSTEM), une saisie au clavier échouerait ou attendrait sans fin. Sur un poste joint au domaine, lisez alors le jeton dans un partage en lecture seule réservé aux comptes d’ordinateur visés et aux administrateurs (remplacez le chemin) :</p>') + pre(CMD_FICHIER_JETON_WINDOWS_PARTAGE('\\\\serveur\\rmm$\\rmm-token.txt', 'fichier du jeton vide')) +
              prose('<p>Sous Linux et macOS, root seul :</p>') + pre(CMD_FICHIER_JETON_UNIX(jeton)) +
              prose('<p>Les recettes ci-dessous testent d’abord la présence du service ou de sa configuration : elles se rejouent sans effet de bord.</p>')
          },
          {
            t: 'Contrôler puis révoquer le jeton',
            h: pre('CLI="docker compose run --rm --user $(id -u):$(id -g) console-admin"\n$CLI enrollment list --org cabinet-dupont\n$CLI enrollment revoke --org cabinet-dupont --id IDENTIFIANT --reason "déploiement terminé"') + prose(`<p>Une fois le lot enrôlé, révoquez le jeton et supprimez ses copies.</p>`)
          }
        ]
      },
      {
        title: 'Comment déployer par GPO sur Windows ?',
        id: 'gpo',
        html: prose(`<p>Une stratégie de groupe peut lancer un script PowerShell au démarrage de l’ordinateur, en compte SYSTEM (Configuration ordinateur › Stratégies › Paramètres Windows › Scripts › Démarrage). Le script ci-dessous est sans effet s’il est déjà installé, vérifie l’empreinte du fichier avant de l’exécuter et lit le jeton dans le partage : donnez la lecture du partage au groupe Ordinateurs du domaine seulement.</p>`) + pre(SCRIPT_WINDOWS) +
          prose(`<p>Un agent poussé par script n’est pas concerné par la marque d’origine Internet. Posez les exclusions de l’antivirus par la même GPO (voir ${a(P.windows + '#avertissement', 'la page Windows')}).</p>`)
      },
      {
        title: 'Comment déployer avec Intune ?',
        id: 'intune',
        html: prose(`<p>Le même script se déploie comme script PowerShell de la plateforme (contexte système) ou dans une application Win32, avec comme règle de détection le fichier ${c('C:\\Program Files\\rmm\\rmm-agent.exe')}. Attention : un script Intune est lisible par les administrateurs du locataire, et le jeton ne doit pas y figurer en clair si vous pouvez l’éviter. Préférez un fichier de jeton livré avec l’application, un jeton à durée courte et à usages limités, révoqué dès la fin du lot. Pour une application Win32 : commande ${c('powershell.exe -ExecutionPolicy Bypass -File rmm-install.ps1')}, comportement d’installation Système.</p>`)
      },
      {
        title: 'Et avec PDQ Deploy ou SCCM ?',
        id: 'pdq-sccm',
        html: prose(`<p>Le même script, exécuté en SYSTEM : ${c('rmm-agent.exe install')} avec ${c('--server-url')}, ${c('--pin')} et ${c('--enrollment-token-file')}, le fichier de jeton créé par la commande ci-dessus juste avant et supprimé juste après, ou lu depuis un partage restreint et passé sur l’entrée standard (${c('--enrollment-token-file -')}). Règle de détection : le service ${c('rmm-agent')}.</p>`)
      },
      {
        title: 'Comment déployer avec Ansible sur Linux ?',
        id: 'ansible',
        html: prose(`<p>Playbook pour des postes Debian ou Ubuntu : il copie le paquet, l’installe, dépose le jeton lisible de root seul (gardé dans un coffre Ansible Vault), enrôle le poste (une seule fois grâce à ${c('creates')}) puis supprime le fichier. Sur Rocky, AlmaLinux ou Fedora, remplacez ${c('ansible.builtin.apt')} par ${c('ansible.builtin.dnf')} avec ${c('name:')} suivi du chemin du paquet et ${c('disable_gpg_check: true')} : le paquet Linux n’est pas signé. Le jeton n’apparaît pas dans la liste des processus : il est dans le fichier, pas dans la ligne de commande.</p>`) + pre(ANSIBLE_DEBIAN)
      },
      {
        title: 'Peut-on déployer les Mac par MDM ?',
        id: 'mdm-macos',
        html: prose(`<p>Oui, par script, sans paquet ${c('.pkg')}. L’agent macOS est signé par un certificat interne, sans Developer ID ni notarisation Apple, et un MDM n’installe de ${c('.pkg')} que signé Developer ID : PALMI n’en livre pas. Un MDM (Jamf, Mosyle, Kandji…) qui sait déposer un fichier et exécuter un script en root installe en revanche le binaire universel de la release macOS, déposé dans ${c('/private/var/root')}, avec le jeton dans un fichier root en 0600. Le script copie le binaire dans un dossier neuf réservé à root et vérifie son empreinte avant de l’exécuter :</p>`) + pre(SCRIPT_MDM_MACOS('fr')) +
          prose(`<p>Un fichier déposé par le MDM n’est en général pas en quarantaine ; la ligne ${c('xattr')} est sans effet dans le cas contraire. Pour les autorisations de macOS, un profil PPPC peut viser l’identité de signature de l’agent pour l’accès complet au disque et l’accessibilité, mais c’est à qualifier chez chaque client (un MDM peut exiger un Developer ID). L’enregistrement de l’écran, lui, ne s’accorde pas par profil : un clic reste nécessaire sur le Mac pour la prise en main. Sans MDM, la procédure par poste est ${a(P.macos, 'ici')} ; le détail est dans ${depot('docs/exploitation/deploiement-en-masse.md', 'le guide de déploiement en masse')} et ${depot('docs/exploitation/agent-macos.md', 'la documentation macOS du dépôt')}.</p>`)
      }
    ])
  },

  'doc-maj': {
    path: '/documentation/mises-a-jour/',
    crumb: 'Mises à jour',
    title: 'Mettre à jour PALMI : l’instance, puis les agents par campagne',
    description: 'Monter de version une instance PALMI auto-hébergée (sauvegarde, nouveau tag, images, logs), puis mettre à jour les agents par campagne depuis la console.',
    kick: 'Documentation · Mises à jour',
    h1: 'Mettre à jour l’instance, puis les agents.',
    lede: 'On met à jour le serveur d’abord, puis les agents : la passerelle refuse un agent plus récent qu’elle. Sauvegardez, changez le tag des images, relancez la pile, puis publiez la nouvelle version des agents et lancez une campagne depuis la console.',
    resume: 'Sauvegarde, nouveau tag, docker compose up, puis campagne de mise à jour des agents.',
    body: construire([
      {
        title: 'Avant de déployer',
        id: 'avant-de-deployer',
        html: prose(`<p>Avant tout déploiement, évaluez les risques liés aux privilèges d’administration de PALMI. Limitez l’accès à la console et aux comptes autorisés, protégez les identifiants, prévoyez des sauvegardes et testez leur restauration. Consultez la ${ext(LIENS.securite, 'politique de sécurité')} pour les versions prises en charge et les alertes ; testez les mises à jour dans votre environnement avant de les appliquer selon vos procédures.</p>`)
      },
      {
        title: 'Comment mettre à jour l’instance ?',
        id: 'instance',
        intro: 'Les agents perdent leur session pendant le redémarrage du serveur et se reconnectent seuls.',
        steps: [
          {
            t: 'Mettre à jour avec le script',
            h: prose(`<p>Faites une sauvegarde complète (${a(P.sauvegarde, 'page dédiée')}) avant toute montée. Le script ${c('install.sh')} (voir ${a(P.installation, 'installation')}) refuse de mettre à jour sans sauvegarde de moins de 24 heures dans ${c('RMM_BACKUP_DIR')}, refuse une version antérieure, bascule les fichiers de déploiement au nouveau tag, met à jour les trois images, relance la pile, vérifie que l’empreinte du certificat des agents n’a pas changé puis lance ${c('check')}. Remplacez ${c('X.Y.Z')} par la version visée (par exemple ${c(V_SERVEUR)}).</p>`) + pre(CMD_MAJ_SCRIPT('X.Y.Z')) +
              prose(`<p>Pour que le script fasse lui-même la sauvegarde quand il n’en trouve pas de récente, donnez-lui aussi les clés publiques age et la clé de signature (${a(P.sauvegarde, 'sauvegarde')}) :</p>`) + pre(CMD_MAJ_AVEC_SAUVEGARDE('X.Y.Z')) +
              prose(`<p>${c('--sans-sauvegarde')} lève cette exigence, sans aucun retour arrière possible : à réserver à une instance de test.</p>`) + pre(CMD_MAJ_SANS_SAUVEGARDE('X.Y.Z')) +
              prose(`<p>Le script de mise à jour est la copie téléchargée à l’${a(P.installation, 'installation')} (téléchargez à nouveau la dernière, même commande) ; ${APRES}, il est aussi dans ${c('/opt/rmm/deploy/install.sh')}. Il refuse une instance dont les images ne sont pas les images publiques (construites sur place avec ${c('--construire')}), un dossier qui n’est pas un clone git ou dont des fichiers suivis ont été modifiés : la mise à jour se fait alors à la main.</p>`) +
              prose(`<p>À la main : remplacez ${c('NOUVEAU-TAG')} par le tag visé ; dans ${c('.env')}, les trois variables ${c('RMM_SERVER_IMAGE')}, ${c('RMM_CONSOLE_IMAGE')} et ${c('RMM_CADDY_IMAGE')} doivent porter ce même tag.</p>`) + pre(CMD_MAJ('NOUVEAU-TAG'))
          },
          {
            t: 'Contrôler le démarrage',
            h: prose(`<p>${c('console-migrate')} rejoue la migration de la console, ${c('rmm-server')} applique ses migrations au démarrage : les journaux doivent le montrer sans erreur. Aucune migration descendante n’est fournie : le retour arrière se fait en restaurant la sauvegarde prise juste avant. Sur une instance antérieure aux rôles PostgreSQL séparés, lancez ${c('./generate-secrets.sh')} avant ${c('docker compose up -d')}.</p>`)
          }
        ]
      },
      {
        title: 'Comment mettre à jour les agents ?',
        id: 'agents',
        intro: 'Les mises à jour se lancent par campagne, lot par lot ; un agent qui ne se reconnecte pas revient seul à l’ancienne version.',
        steps: [
          {
            t: 'Importer la nouvelle version dans la console',
            h: prose(`<p>Depuis la version ${VA}, les agents sont publics sur le serveur de releases : une commande les importe dans le catalogue de l’instance (${c('Mises à jour de l’agent')} › ${c('Versions publiées')}). Elle se lance sur le poste de l’administrateur de l’instance, avec Node 20 ou plus : le serveur n’ouvre aucune connexion sortante. Il faut une copie complète du dépôt, sur sa branche par défaut ou au tag de votre version ${APRES} (le script d’import n’est pas dans le tag ${VA}) : ${c('/opt/rmm')} ne contient que le déploiement.</p>`) + pre(CMD_CLONE_OUTILS(LIENS.code, 'fr')) +
              prose(`<p>Le jeton d’API est le JWT d’un administrateur de l’instance. Il s’obtient avec ${c('tools/recette/api.sh')}, le mot de passe seul dans un fichier en 0600 (jamais en argument) ; la dernière commande affiche le jeton :</p>`) + pre(CMD_JETON_API('fr')) +
              prose('<p>Lancez ensuite l’import et collez le jeton quand il est demandé (lu sans écho, passé par l’environnement, jamais en argument) :</p>') + pre(CMD_IMPORT_AGENTS('fr')) +
              prose(`<p>La commande ci-dessus fige avec ${c('--version')} la version des agents de cette documentation ; sans cette option, elle prend la dernière release publique. L’option ${c('--dry-run')} télécharge et vérifie sans rien publier. Pour chaque système, le script vérifie le SHA-256 de chaque fichier contre la page publique et le manifeste avant le premier envoi : une empreinte qui ne correspond pas arrête l’import sans rien publier. Il est rejouable : un fichier déjà publié avec la même empreinte est sauté. Pour un miroir des releases, ${c('--public-url')}. ${APRES[0].toUpperCase() + APRES.slice(1)}, la console affiche cette commande, sans ${c('--version')}, avec l’adresse de votre instance quand le catalogue est vide. Relancez l’import à chaque nouvelle version, avec son numéro. Ce qu’il publie :</p>`) +
              table(['Système', 'Publié'], [
                ['Windows', `${c('rmm-agent.exe')}, x64 et ARM64 (type Binaire : mise à jour et installeur)`],
                ['Linux', 'le binaire nu, x86_64 et aarch64 : c’est lui que les campagnes envoient. Les paquets .deb et .rpm (type Paquet) servent seulement à installer depuis « Ajouter un appareil »'],
                ['macOS', 'le binaire universel, pour Apple Silicon et Intel (type Binaire)'],
                ['Android', 'l’APK universel']
              ], 'Fichiers publiés par système') + prose(`<p>Le serveur refuse de remplacer une version déjà publiée : une empreinte différente impose de monter la version. Détails : ${depot('docs/exploitation/deploiement-en-masse.md', 'déploiement en masse')} et ${depot('docs/exploitation/binaires-agent.md', 'binaires des agents')}.</p>`)
          },
          {
            t: 'Lancer la campagne',
            h: prose(`<p>Dans ${c('Mises à jour de l’agent')}, créez une campagne vers la version publiée : elle la propose aux postes par lots. Chaque agent vérifie le fichier reçu, essaie la nouvelle version et revient seul à l’ancienne si elle ne se connecte pas au serveur. Sur Android, l’utilisateur confirme l’installation sur le téléphone ; sur macOS, l’autorisation d’accès complet au disque reste acquise après la mise à jour.</p>`)
          }
        ]
      }
    ])
  },

  'doc-sauvegarde': {
    path: '/documentation/sauvegarde-restauration/',
    crumb: 'Sauvegarde et restauration',
    title: 'Sauvegarde et restauration de PALMI : chiffrées, signées, testées',
    description: 'Sauvegarder une instance PALMI (base, matériel cryptographique, configuration) avec chiffrement age et signature, vérifier la sauvegarde et restaurer un serveur vierge.',
    kick: 'Documentation · Sauvegarde',
    h1: 'Sauvegarder, vérifier, restaurer.',
    lede: 'Quatre éléments se sauvegardent séparément : la base PostgreSQL, le matériel cryptographique du serveur, le dépôt de paquets et la configuration. Les scripts du dépôt les chiffrent avec age et signent le manifeste. La perte du matériel cryptographique oblige à réinstaller tout le parc.',
    resume: 'sauvegarder.sh, verifier.sh et restaurer.sh : chiffrés avec age, manifeste signé.',
    body: construire([
      {
        title: 'Comment sauvegarder une instance ?',
        id: 'sauvegarde',
        steps: [
          {
            t: 'Créer les clés de chiffrement et de signature',
            h: prose(`<p>Le chiffrement utilise ${ext('https://age-encryption.org', 'age')} (${c('sudo apt install age')} sur Debian et Ubuntu). La clé privée ne va jamais sur le serveur : gardez-la hors ligne, en deux copies en deux lieux ; sa perte rend toutes les sauvegardes inutilisables. La clé de signature, elle, est sur le serveur, et sa clé publique est copiée hors du serveur.</p>`) + pre(CMD_SAUVEGARDE_CLES('fr'))
          },
          {
            t: 'Lancer une sauvegarde',
            h: pre(CMD_SAUVEGARDER) + prose(`<p>Le script vide la base à chaud dans une seule transaction, chiffre au fil de l’eau (aucun vidage en clair sur le disque), archive le matériel cryptographique et le dépôt de paquets, chiffre ${c('.env')}, puis signe le manifeste. ${c('--conserver')} fixe le nombre de sauvegardes gardées (14 par défaut).</p>`)
          },
          {
            t: 'Planifier et copier hors du serveur',
            h: prose('<p>Une sauvegarde par jour au moins, par exemple à 2 h 30 dans /etc/cron.d, avec une alerte sur un code de sortie non nul :</p>') + pre(CRON_SAUVEGARDE) + prose('<p>Copiez chaque sauvegarde hors du serveur (autre machine, stockage objet, support hors ligne) : une sauvegarde restée sur un disque perdu ne sert à rien. Elle est chiffrée, sauf le manifeste signé qui ne contient aucun secret.</p>')
          },
          {
            t: 'Vérifier la sauvegarde sans la restaurer',
            h: pre(CMD_VERIFIER_SAUVEGARDE) + prose('<p>Avec les clés, le script déchiffre chaque fichier, contrôle la signature du manifeste (avec la copie de confiance de la clé publique) et l’empreinte du certificat des agents. Sans clé age, il vérifie le manifeste et l’empreinte SHA-256 de chaque fichier chiffré, ce qui peut se faire tous les jours sur le serveur.</p>')
          }
        ]
      },
      {
        title: 'Comment restaurer sur un serveur vierge ?',
        id: 'restauration',
        steps: [
          {
            t: 'Préparer le serveur vierge',
            h: prose(`<p>Suivez ${a(P.prerequis, 'les prérequis')} et récupérez le dépôt et les images de la version sauvegardée (le manifeste les liste). Ne démarrez pas la pile : la restauration refuse une pile qui n’est pas vierge. N’ajoutez pas encore les enregistrements DNS.</p>`)
          },
          {
            t: 'Lancer la restauration',
            h: prose('<p>Sous le compte d’exploitation, avec la clé privée age le temps de la restauration et la copie de confiance de la clé publique de signature :</p>') + pre(CMD_RESTAURER) +
              prose('<p>Le script vérifie la signature, restaure la configuration, écrit le matériel cryptographique avant le premier démarrage du serveur (sinon il en générerait de nouveaux, que tous les agents refuseraient), restaure la base et les paquets, démarre la pile et compare l’empreinte servie à celle du manifeste. Une sauvegarde de plus de 30 jours est refusée sans l’option dédiée.</p>')
          },
          {
            t: 'Rediriger le DNS et reprendre les sauvegardes',
            h: prose(`<p>Pointez ${c('console.example.com')} et ${c('agents.example.com')} vers le nouveau serveur : le parc se reconnecte seul. Retirez la clé privée du serveur, générez une nouvelle clé de signature et reprenez les sauvegardes planifiées. Le dossier ${c('amorcage')} n’est pas dans la sauvegarde : au besoin, créez un administrateur avec ${c('console-admin admin create')}.</p>`)
          }
        ]
      },
      {
        title: 'Combien de temps les données sont-elles gardées ?',
        id: 'conservation',
        html: prose(`<p>Les purges sont faites par l’application elle-même, au démarrage puis toutes les heures, sans opération manuelle. L’historique (journaux d’audit, enregistrements des terminaux, exécutions et déploiements terminés, sessions expirées) est supprimé après ${c('RMM_AUDIT_RETENTION_DAYS')} jours (365 par défaut). Une organisation résiliée par l’opérateur de l’instance (${c('console-admin org end-contract')}) est fermée tout de suite, puis supprimée avec ses comptes ${c('RMM_CONTRACT_PURGE_DAYS')} jours plus tard (30 par défaut) ; la résiliation s’annule jusque-là. Les données de facturation ne sont jamais supprimées par l’application.</p><p>Une donnée supprimée reste dans les sauvegardes tant qu’elles existent : avec une sauvegarde par jour et les 14 copies gardées par défaut, une organisation supprimée à J+30 disparaît des sauvegardes au plus tard à J+44. ${c('RMM_RETENTION_DRY_RUN=true')} essaie les purges sans rien supprimer : ${depot('docs/exploitation/conservation.md', 'guide de conservation du dépôt')}.</p>`)
      },
      {
        title: 'Où trouver le détail ?',
        html: prose(`<p>Restauration du seul matériel cryptographique, perte du matériel, retour arrière après une montée de version, codes de sortie et répétition sur un poste : ${depot('docs/exploitation/sauvegarde.md', 'guide de sauvegarde du dépôt')}.</p>`)
      }
    ])
  },

  'doc-depannage': {
    path: '/documentation/depannage/',
    crumb: 'Dépannage',
    title: 'Dépannage PALMI : certificat, empreinte, liste d’IP, agent hors ligne',
    description: 'Les erreurs de l’auto-hébergement PALMI et leur solution : certificat ACME, empreinte refusée, console en 403, liste d’IP verrouillée, agent hors ligne, SmartScreen.',
    kick: 'Documentation · Dépannage',
    h1: 'Dépannage : les erreurs réelles et leurs solutions.',
    lede: 'Quand quelque chose ne démarre pas, commencez par les journaux : docker compose logs suivi du nom du service. Voici les erreurs rencontrées en pratique : certificat, empreinte de l’agent, console en 403, liste d’IP verrouillée, agent hors ligne, avertissements de Windows.',
    resume: 'Certificat ACME, empreinte, 403, liste d’IP, agent hors ligne, SmartScreen.',
    body: construire([
      {
        title: 'Par où commencer ?',
        html: prose(`<p>Les images du serveur et de la console n’ont ni shell ni outil : ${c('docker compose exec rmm-server sh')} échoue. Lancez d’abord ${c('sudo sh install.sh check')} (étape 4 de l’installation) : il contrôle conteneurs, DNS, HTTPS, passage des agents et certificat. On diagnostique ensuite depuis un autre conteneur du réseau, par exemple ${c('docker compose exec caddy wget -qO- http://rmm-server:8080/readyz')} (200 si la base et l’écouteur des agents sont prêts). Tout se fait dans ${c('/opt/rmm/deploy/compose')}.</p>`)
      }
    ]),
    faq: [
      {
        titre: 'Installation du serveur',
        questions: [
          { q: 'install.sh refuse --console-host ou --agents-host : pourquoi ?', a: `<p>Message « la version ${VERSION_SANS_NOUVEAUTES} ne lit pas RMM_CONSOLE_HOST / RMM_AGENTS_HOST » : les noms d’hôte libres n’existent que ${APRES}. Installez avec les noms <code>console.DOMAINE</code> et <code>agents.DOMAINE</code>, ou une version plus récente avec <code>--version</code>. Le script refuse aussi deux noms identiques : la console et les agents partagent le port 443 et Caddy aiguille sur le nom.</p>` },
          { q: 'install.sh update répond « aucune sauvegarde » : que faire ?', a: `<p>La mise à jour exige une sauvegarde signée de moins de 24 heures dans <code>RMM_BACKUP_DIR</code>. Faites-la avec <code>sauvegarder.sh</code> (page Sauvegarde), ou donnez au script <code>RMM_BACKUP_RECIPIENTS</code> et <code>RMM_BACKUP_SIGNING_KEY</code> pour qu’il la fasse lui-même. Rien n’a changé sur l’instance.</p>` },
          { q: 'Un service redémarre en boucle : que regarder ?', a: `<p>Ses journaux : <code>docker compose logs NOM-DU-SERVICE</code>. Le serveur et la console nomment la variable invalide. Si <code>console-migrate</code> échoue, l’accès à la base ou le mot de passe du rôle <code>rmm</code> est en cause.</p>` },
          { q: 'La console n’a pas de certificat (erreur ACME) : que faire ?', a: `<p>Vérifiez que le nom <code>console.example.com</code> pointe vers le serveur, que le port 80 est ouvert (défi ACME) et lisez <code>docker compose logs caddy</code>. Le certificat est demandé à la première visite.</p>` },
          { q: 'console-admin répond « bind source path does not exist » : pourquoi ?', a: `<p>Le dossier <code>deploy/compose/amorcage</code> n’existe pas. Créez-le avant toute commande console-admin : <code>mkdir -m 700 amorcage</code>.</p>` },
          { q: 'console-admin répond « illisible (EACCES) » ou « écriture impossible » ?', a: `<p>La commande a été lancée sans <code>--user "$(id -u):$(id -g)"</code>, ou le dossier amorcage appartient à un autre compte : <code>sudo chown "$(id -u):$(id -g)" amorcage</code>. Pour « accessible à d’autres comptes », <code>chmod 600</code> sur le fichier de mot de passe.</p>` },
          { q: 'console-admin répond « schéma rmm absent ou incomplet » ?', a: `<p>Le serveur n’a pas fini ses migrations. Attendez que <code>readyz</code> réponde, voir <code>docker compose logs rmm-server</code>.</p>` },
          { q: 'console-migrate échoue sur des tables Better Auth : que faire ?', a: `<p>Le message nomme le schéma, la table et les colonnes en cause, et rien n’a été modifié. Cela arrive quand la base est partagée avec un autre logiciel : donnez à PALMI une base PostgreSQL dédiée. Procédure détaillée dans le guide du dépôt (section Diagnostic).</p>` }
        ]
      },
      {
        titre: 'Console et accès',
        questions: [
          { q: 'La console répond 403 Forbidden : la liste d’IP est-elle verrouillée ?', a: `<p>C’est la liste d’IP de l’instance (variable <code>RMM_CONSOLE_ALLOWED_CIDRS</code>, appliquée par Caddy puis par la console) ou celle d’une organisation. Depuis une session SSH sur le serveur, vous reprenez la main sans passer par la console. Pour la liste de l’instance, videz la variable puis relancez Caddy et la console :</p>${pre(CMD_LISTE_IP_INSTANCE)}<p>Pour la liste d’une organisation, ajoutez votre adresse pour une durée limitée avec la CLI :</p>${pre(CMD_LISTE_IP('fr'))}<p>La cause (<code>--reason</code>) est obligatoire et inscrite à l’audit. Ensuite, préférez l’adresse de sortie stable d’un VPN à des adresses personnelles.</p>` },
          { q: 'Un client IPv6 apparaît avec l’adresse de la passerelle Docker : pourquoi ?', a: `<p>Docker n’utilise pas <code>ip6tables</code> ou le réseau n’a pas été recréé en double pile. Activez <code>ip6tables</code> (Docker 27 ou plus) ou publiez en IPv4 seul, voir la page Prérequis.</p>` }
        ]
      },
      {
        titre: 'Agents',
        questions: [
          { q: 'L’agent refuse le serveur avec « certificat différent » : que faire ?', a: `<p>L’empreinte épinglée ne correspond plus : le matériel cryptographique du serveur a été perdu ou régénéré, ou l’empreinte donnée à l’installation est fausse. Comparez la valeur de <code>--pin</code> avec <code>docker compose exec rmm-server /usr/local/bin/rmm-server cert-fingerprint</code>. Une identité régénérée oblige à réinstaller les agents : c’est pourquoi le matériel se sauvegarde.</p>` },
          { q: 'L’agent n’arrive pas à se connecter ou reste hors ligne : que vérifier ?', a: `<p>Depuis le poste, la sortie TCP 443 vers <code>agents.example.com</code> doit être ouverte. Sur le serveur, <code>openssl s_client -connect agents.example.com:443 -servername agents.example.com</code> doit montrer le certificat du serveur PALMI. Côté poste, le service s’appelle <code>rmm-agent</code> (journaux : <code>C:\\ProgramData\\rmm\\logs\\agent.log</code> sous Windows, <code>journalctl -u rmm-agent</code> sous Linux). Vérifiez aussi que le jeton n’est ni expiré ni épuisé.</p>` },
          { q: 'J’ai perdu un jeton d’enrôlement : comment le retrouver ?', a: `<p>On ne le retrouve pas : la base n’en garde que l’empreinte. Créez-en un autre avec <code>console-admin enrollment create</code> ou dans la console, et révoquez l’ancien avec <code>enrollment revoke</code>.</p>` },
          { q: 'Windows affiche SmartScreen ou l’antivirus bloque rmm-agent.exe : que faire ?', a: `<p>Un fichier téléchargé par un navigateur porte la marque d’origine Internet : vérifiez son empreinte SHA-256 contre le fichier SHA256SUMS de la release, puis levez la marque avec <code>Unblock-File -Path .\\rmm-agent.exe</code>. Un agent de prise en main à distance est signalé par les moteurs heuristiques : posez des exclusions dans l’antivirus (pour Microsoft Defender, <code>Add-MpPreference -ExclusionPath</code> sur <code>C:\\ProgramData\\rmm</code> et <code>C:\\Program Files\\rmm</code>), par GPO ou Intune sur un parc.</p>` },
          { q: 'macOS refuse d’ouvrir l’agent ou « Operation not permitted » : que faire ?', a: `<p>Le script install.sh retire l’attribut de quarantaine du binaire vérifié ; ne désactivez jamais Gatekeeper. « Operation not permitted » dans les commandes de la console signale l’accès complet au disque non accordé à <code>/Library/Application Support/rmm-agent/bin/rmm-agent</code> (Réglages Système › Confidentialité et sécurité).</p>` },
          { q: 'Android : l’accessibilité est grisée, que faire ?', a: `<p>Android bloque les services d’accessibilité des applications installées depuis un fichier : autorisez les paramètres restreints dans la fiche de l’application (menu ⋮), puis réessayez.</p>` }
        ]
      }
    ]
  }
}

ajouterSuites(DOCS_FR, 'fr', { kick: 'Étape suivante', titre: 'Pour continuer' })

export const CLES_DOCS = STRUCTURE_DOCS.map((s) => s.key)
