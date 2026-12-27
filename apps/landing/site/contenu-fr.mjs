// Contenu français du site PALMI (issue #178). Aucun fait inventé : chaque affirmation vient du dépôt
// (console apps/console, aide intégrée packages/user-docs, docs/CDC.md, docs/exploitation, SECURITY.md,
// pages juridiques) ; la PR liste ce qui manque. Pas de chiffre de parc, de client ni de comparatif ; les prix viennent du seul fichier tarifs.mjs.
// Chaque page s'ouvre sur une réponse directe (lede), puis le détail en listes et tableaux.
import { cards, esc, points, prose, table } from './composants.mjs'
import { LIENS } from './textes.mjs'
import { TARIFS as T, bouton, boutonsAttente, eur, MENTION_MCP, formulaireTarifs, mensuelCloud, niveauxSupport, SUPPORT } from './tarifs.mjs'

const L = 'fr'
const a = (href, text) => href.startsWith('http') ? `<a href="${href}" rel="noopener">${text}</a>` : `<a href="${href}">${text}</a>`
const OUI = 'Oui'
const NON = 'Non'

/** Systèmes de l'agent (aide intégrée, « Avant de commencer »). */
const SYSTEMES = table(['Système', 'Versions prises en charge', 'Architectures'], [
  ['Windows', 'Windows 10 et 11, Windows Server', 'x64 ; Windows 11 en ARM64'],
  ['Linux', 'Debian 12 et 13, Ubuntu 24.04 et 26.04 (paquet .deb) ; Rocky Linux 9, AlmaLinux 9, Fedora 44 et 45 (paquet .rpm), avec systemd', 'x86_64, aarch64'],
  ['macOS', 'Les deux dernières versions majeures', 'Apple Silicon et Intel'],
  ['Android', 'Android 10 ou plus récent, en assistance accompagnée', 'Téléphones et tablettes']
], 'Systèmes pris en charge par l’agent PALMI')

export const FR = {
  accueil: {
    path: '/',
    crumb: 'Accueil',
    title: 'PALMI · RMM open source, prise en main à distance pour MSP',
    description: 'PALMI, RMM open source sous AGPL-3.0 : prise en main à distance, scripts, déploiements et journaux Windows, pour MSP et services informatiques.',
    resume: 'Console libre d’administration et de prise en main à distance du parc.'
  },

  fonctionnalites: {
    path: '/fonctionnalites/',
    crumb: 'Fonctionnalités',
    title: 'Fonctionnalités de PALMI · Console libre de prise en main et d’administration',
    description: 'Inventaire, bureau et terminal à distance, scripts, déploiements, correctifs et journaux Windows, journal d’audit : toutes les fonctions de PALMI.',
    kick: 'Fonctionnalités',
    h1: 'Tout ce qu’on fait sur un poste, depuis la console.',
    lede: 'PALMI est une console web libre qui réunit l’inventaire du parc, la prise en main à distance, les scripts, les déploiements de logiciels, les correctifs et les journaux Windows. Chaque action passe par l’agent installé sur l’appareil et laisse une trace dans le journal d’audit de l’organisation. Toutes les fonctions sont incluses, aucune n’est réservée.',
    resume: 'Toutes les fonctions de la console, appareil par appareil ou sur un groupe.',
    body: [
      {
        kick: 'Connaître le parc',
        title: 'Que sait la console de chaque appareil ?',
        body: cards([
          { icon: 'i-inventory-2', title: 'Inventaire du parc', text: 'Matériel, système, disques, réseau et logiciels installés de chaque appareil, rangé par groupe.', href: '/fonctionnalites/inventaire/' },
          { icon: 'i-computer', title: 'Agent et enrôlement', text: 'Un jeton d’enrôlement, une commande d’installation, et l’appareil apparaît dans la console.', href: '/fonctionnalites/agent/' }
        ], L, { two: true })
      },
      {
        kick: 'Intervenir',
        title: 'Comment intervenir sur un appareil à distance ?',
        alt: true,
        body: cards([
          { icon: 'i-screen-share', title: 'Bureau à distance', text: 'Prendre la main sur l’écran depuis le navigateur, avec le consentement réglé par groupe.', href: '/fonctionnalites/bureau-a-distance/' },
          { icon: 'i-terminal', title: 'Terminal à distance', text: 'PowerShell, cmd, sh ou Bash, en SYSTEM ou au nom de l’utilisateur connecté, session enregistrée.', href: '/fonctionnalites/terminal-a-distance/' },
          { icon: 'i-folder-open', title: 'Transfert de fichiers', text: 'Parcourir, envoyer et récupérer des fichiers, avec une empreinte vérifiée de bout en bout.', href: '/fonctionnalites/transfert-de-fichiers/' }
        ], L)
      },
      {
        kick: 'Automatiser',
        title: 'Comment agir sur plusieurs appareils à la fois ?',
        body: cards([
          { icon: 'i-terminal', title: 'Scripts', text: 'Une bibliothèque de scripts par organisation, lancés sur une sélection ou un groupe, résultat par appareil.', href: '/fonctionnalites/scripts/' },
          { icon: 'i-sync', title: 'Tâches planifiées', text: 'Un script de la bibliothèque relancé selon une récurrence cron, avec rattrapage des appareils hors ligne.', href: '/fonctionnalites/taches-planifiees/' },
          { icon: 'i-policy', title: 'Agents IA', text: 'Brancher un assistant IA en lecture ; il propose, un humain valide dans la console.', href: '/fonctionnalites/agents-ia/' }
        ], L)
      },
      {
        kick: 'Déployer et corriger',
        title: 'Comment installer des logiciels et des correctifs ?',
        alt: true,
        body: cards([
          { icon: 'i-rocket-launch', title: 'Déploiement de logiciels', text: 'MSI, EXE silencieux, winget, .deb et .rpm, suivis appareil par appareil.', href: '/fonctionnalites/deploiement-logiciels/' },
          { icon: 'i-system-update-alt', title: 'Correctifs Windows', text: 'Les correctifs en attente de chaque poste, installés tout de suite ou à l’heure choisie.', href: '/fonctionnalites/correctifs-windows/' },
          { icon: 'i-policy', title: 'Fenêtres de maintenance', text: 'Les plages horaires dans lesquelles déploiements et tâches ont le droit de démarrer.', href: '/fonctionnalites/fenetres-de-maintenance/' }
        ], L)
      },
      {
        kick: 'Tracer',
        title: 'Comment savoir ce qui s’est passé ?',
        body: cards([
          { icon: 'i-receipt-long', title: 'Journaux Windows', text: 'L’Observateur d’événements des postes, lu depuis la console sans ouvrir de session.', href: '/fonctionnalites/journaux-windows/' },
          { icon: 'i-history', title: 'Journal d’audit', text: 'Qui a fait quoi, sur quel appareil, et quand : réussites et échecs, en ajout seul.', href: '/fonctionnalites/journal-d-audit/' }
        ], L, { two: true })
      },
      {
        kick: 'Par système',
        title: 'Quelles fonctions sur quel système ?',
        alt: true,
        body: table(['Fonction', 'Windows', 'Linux', 'macOS', 'Android'], [
          [a('/fonctionnalites/bureau-a-distance/', 'Bureau à distance'), OUI, 'Oui (X11, ou Wayland sous GNOME ou KDE Plasma)', OUI, 'Oui, avec l’accord de l’utilisateur à chaque session'],
          [a('/fonctionnalites/terminal-a-distance/', 'Terminal à distance'), 'Oui (PowerShell, cmd)', 'Oui (sh, Bash)', 'Oui (sh, Bash)', NON],
          [a('/fonctionnalites/transfert-de-fichiers/', 'Transfert de fichiers'), OUI, OUI, OUI, NON],
          [a('/fonctionnalites/scripts/', 'Scripts et tâches planifiées'), 'Oui (PowerShell, cmd)', 'Oui (sh, Bash)', 'Oui (sh, Bash)', NON],
          [a('/fonctionnalites/deploiement-logiciels/', 'Déploiement de logiciels'), 'Oui (MSI, EXE, winget)', 'Oui (.deb, .rpm)', NON, NON],
          [a('/fonctionnalites/correctifs-windows/', 'Correctifs'), OUI, NON, NON, NON],
          [a('/fonctionnalites/journaux-windows/', 'Journaux d’événements'), OUI, NON, NON, NON]
        ], 'Fonctions de PALMI par système d’exploitation') + prose(`<p>Systèmes et versions de l’agent : voir ${a('/fonctionnalites/agent/', 'l’agent PALMI')}.</p>`)
      }
    ]
  },

  inventaire: {
    path: '/fonctionnalites/inventaire/',
    crumb: 'Inventaire du parc',
    title: 'Inventaire du parc informatique · PALMI',
    description: 'Inventaire matériel et logiciel de chaque appareil, groupes, recherche par logiciel et par version, export CSV : l’inventaire du parc dans PALMI.',
    kick: 'Connaître le parc',
    h1: 'Inventaire du parc : chaque appareil, son matériel, ses logiciels.',
    lede: 'PALMI tient l’inventaire de chaque appareil enrôlé : système, matériel, disques, réseau et logiciels installés, remontés par l’agent. La console retrouve en une recherche les appareils qui ont un logiciel donné, dans une version donnée.',
    resume: 'Matériel, système et logiciels de chaque appareil, recherche par version.',
    body: [
      {
        title: 'Que contient la fiche d’un appareil ?',
        body: table(['Rubrique', 'Informations remontées par l’agent'], [
          ['Système', 'Nom d’hôte, domaine, système d’exploitation (nom, version, build, architecture), heure de démarrage, utilisateurs connectés'],
          ['Matériel', 'Fabricant, modèle, numéro de série, processeur, cœurs et threads, mémoire'],
          ['Disques', 'Point de montage, système de fichiers, espace total et libre'],
          ['Réseau', 'Interfaces, adresses MAC et adresses IP'],
          ['Logiciels', 'Nom, version, éditeur et date d’installation de chaque logiciel installé'],
          ['Téléphones et tablettes', 'Informations propres au mobile : batterie, niveau de correctif de sécurité, réseau']
        ], 'Contenu de l’inventaire d’un appareil')
      },
      {
        title: 'Comment retrouver un logiciel sur le parc ?',
        alt: true,
        body: points([
          { icon: 'i-inventory-2', title: 'Recherche par logiciel et par version', text: 'Quels appareils ont tel logiciel, et dans quelle version : nom exact (casse indifférente), version facultative.' },
          { icon: 'i-receipt-long', title: 'Logiciels d’un appareil', text: 'La liste des logiciels de chaque appareil, filtrable par nom, éditeur ou version.' },
          { icon: 'i-download', title: 'Export CSV', text: 'La liste des appareils s’exporte en CSV.' }
        ])
      },
      {
        title: 'Comment le parc est-il organisé ?',
        body: points([
          { icon: 'i-apartment', title: 'Une organisation par client', text: 'Chaque organisation ne voit que ses appareils. Voir la page Prestataires et MSP.' },
          { icon: 'i-dns', title: 'Groupes d’appareils', text: 'Les appareils se rangent par groupe ; un groupe sert de cible aux scripts, aux tâches planifiées et règle le consentement à la prise en main.' },
          { icon: 'i-history', title: 'Un appareil retiré garde son historique', text: 'La suppression est logique : nom d’hôte et historique restent consultables.' },
          { icon: 'i-vpn-key', title: 'Qui voit, qui gère', text: 'Tous les rôles voient les appareils ; seuls propriétaires et administrateurs gèrent appareils et groupes.' }
        ])
      }
    ]
  },

  agent: {
    path: '/fonctionnalites/agent/',
    crumb: 'Agent et enrôlement',
    title: 'Agent PALMI : installation, enrôlement et mises à jour',
    description: 'L’agent PALMI pour Windows, Linux, macOS et Android : systèmes pris en charge, enrôlement par jeton, connexion sortante, mises à jour par campagne avec retour arrière.',
    kick: 'Agent',
    h1: 'L’agent PALMI : installé une fois, il rejoint seul la console.',
    lede: 'L’agent est un service installé sur chaque appareil à administrer, écrit en Rust et publié sous AGPL-3.0 comme le reste de PALMI. Il ouvre lui-même une connexion sortante vers votre serveur et n’ouvre aucun port en écoute sur l’appareil. Un jeton d’enrôlement suffit pour qu’il apparaisse dans la console.',
    resume: 'Systèmes pris en charge, enrôlement par jeton, mises à jour par campagne.',
    body: [
      { title: 'Sur quels systèmes l’agent fonctionne-t-il ?', body: SYSTEMES + prose('<p>Sur un autre système ou une autre version, l’agent peut démarrer, mais rien n’y est testé ni garanti. iOS et iPadOS ne sont pas pris en charge.</p>') },
      {
        title: 'Comment enrôler un appareil ?',
        alt: true,
        body: points([
          { icon: 'i-vpn-key', title: '1. Créer un jeton d’enrôlement', text: 'Libellé, groupe de destination, validité de 1 heure à 30 jours, nombre d’usages. Le jeton n’est affiché qu’une fois : le serveur n’en garde que l’empreinte.' },
          { icon: 'i-download', title: '2. Lancer la commande d’installation', text: 'La console donne l’agent et la commande du système choisi, avec l’adresse du serveur et l’empreinte de son certificat.' },
          { icon: 'i-terminal', title: '3. Saisir le jeton au clavier', text: 'Le jeton n’est jamais passé en argument : il est demandé au clavier et transmis par l’entrée standard, absent de l’historique et de la liste des processus.' },
          { icon: 'i-computer', title: '4. L’appareil apparaît dans la console', text: 'Dans le groupe choisi à la création du jeton. Sur Android, un QR code relie le téléphone.' }
        ])
      },
      {
        title: 'Comment l’agent tourne-t-il sur l’appareil ?',
        body: table(['Système', 'Fonctionnement'], [
          ['Windows', 'Service Windows à démarrage automatique, compte SYSTEM'],
          ['Linux', 'Service systemd, compte root'],
          ['macOS', 'Service launchd, compte root ; la prise en main demande les autorisations Enregistrement de l’écran et Accessibilité'],
          ['Android', 'Application (hors Play Store, installée depuis un fichier APK), sans terminal, fichiers ni scripts']
        ], 'Fonctionnement de l’agent par système')
      },
      {
        title: 'Comment l’agent se met-il à jour ?',
        alt: true,
        body: points([
          { icon: 'i-sync', title: 'Par campagne, par lots', text: 'L’administrateur de l’instance publie une version ; une campagne la propose aux appareils par lots.' },
          { icon: 'i-check-circle', title: 'Retour arrière automatique', text: 'L’agent vérifie le fichier reçu, essaie la nouvelle version et revient seul à l’ancienne si elle ne se connecte pas au serveur.' },
          { icon: 'i-dns', title: 'Serveur d’abord', text: 'Le serveur se met à jour avant les agents : il refuse un agent plus récent que lui.' },
          { icon: 'i-download', title: 'Désinstallation', text: 'La désinstallation garde l’identité de l’appareil, pour une réinstallation sans nouveau jeton ; une option efface tout.' }
        ])
      }
    ]
  },

  'bureau-a-distance': {
    path: '/fonctionnalites/bureau-a-distance/',
    crumb: 'Bureau à distance',
    title: 'Bureau à distance depuis le navigateur · PALMI',
    description: 'Prise en main à distance de postes Windows, Linux, macOS et Android depuis le navigateur, sans port entrant chez le client, avec consentement réglé par groupe.',
    kick: 'Intervenir',
    h1: 'Bureau à distance : prendre la main depuis le navigateur.',
    lede: 'Avec PALMI, un technicien prend la main sur l’écran d’un appareil Windows, Linux, macOS ou Android depuis le navigateur, sans logiciel à installer de son côté et sans port à ouvrir chez le client. Le consentement de l’utilisateur se règle par groupe d’appareils, et chaque session est consignée dans le journal d’audit.',
    resume: 'Prendre la main sur l’écran depuis le navigateur, consentement par groupe.',
    body: [
      {
        title: 'L’utilisateur est-il prévenu ?',
        body: table(['Réglage du groupe', 'Ce qui se passe'], [
          ['Demander', 'L’utilisateur de l’appareil doit accepter chaque prise en main ; refus ou absence de réponse : pas de session.'],
          ['Notifier', 'L’utilisateur est prévenu, sans avoir à accepter.'],
          ['Aucun', 'Ni demande ni notification : réservé aux serveurs et postes sans utilisateur.'],
          ['Android', 'L’utilisateur accepte toujours le partage de son écran, à chaque session.']
        ], 'Consentement à la prise en main') + prose('<p>Sous Windows, en mode Demander ou Notifier : si un utilisateur ouvre sa session pendant une prise en main commencée sur l’écran de connexion, l’image et les entrées sont suspendues et le consentement de ce mode lui est appliqué ; un refus ou une absence de réponse ferme la session.</p>')
      },
      {
        title: 'Que permet une session ?',
        alt: true,
        body: points([
          { icon: 'i-screen-share', title: 'Un écran ou tous les écrans', text: 'Choix de l’écran affiché, qualité Économe, Équilibrée ou Haute ; vidéo H.264, avec un repli en images.' },
          { icon: 'i-policy', title: 'Bureau sécurisé de Windows', text: 'Le contrôle de compte d’utilisateur et l’écran de verrouillage restent affichés ; Ctrl+Alt+Suppr est envoyé sous Windows.' },
          { icon: 'i-receipt-long', title: 'Presse-papiers', text: 'Copier-coller de texte entre le navigateur et l’appareil, jusqu’à 128 Kio.' },
          { icon: 'i-apartment', title: 'Session partagée', text: 'Plusieurs techniciens peuvent suivre la même session.' }
        ])
      },
      {
        title: 'Sur quels systèmes ?',
        body: table(['Système', 'Prise en main'], [
          ['Windows', 'Oui'],
          ['Linux', 'Session X11, ou Wayland sous GNOME ou KDE Plasma ; les autres bureaux Wayland ne sont pas pris en charge'],
          ['macOS', 'Session ouverte, avec les autorisations Enregistrement de l’écran et Accessibilité accordées à l’agent'],
          ['Android', 'Assistance accompagnée, avec l’accord de l’utilisateur à chaque session']
        ], 'Bureau à distance par système')
      },
      {
        title: 'Qui peut prendre la main, et comment est-ce tracé ?',
        alt: true,
        body: points([
          { icon: 'i-vpn-key', title: 'Rôles autorisés', text: 'Propriétaire, administrateur et technicien ; le rôle lecture seule ne prend pas la main.' },
          { icon: 'i-history', title: 'Journal d’audit', text: 'Ouverture, techniciens connectés et durée de chaque session sont consignés.' },
          { icon: 'i-policy', title: 'Fonction désactivable', text: 'Un propriétaire ou un administrateur peut couper la prise en main pour toute l’organisation ; les sessions ouvertes se ferment aussitôt.' }
        ])
      }
    ]
  },

  'terminal-a-distance': {
    path: '/fonctionnalites/terminal-a-distance/',
    crumb: 'Terminal à distance',
    title: 'Terminal à distance PowerShell, cmd et Bash · PALMI',
    description: 'Terminal à distance PowerShell, cmd, sh ou Bash sur Windows, Linux et macOS, en SYSTEM ou au nom de l’utilisateur, sessions enregistrées et relues.',
    kick: 'Intervenir',
    h1: 'Terminal à distance : PowerShell ou shell, sans prise en main.',
    lede: 'PALMI ouvre un terminal PowerShell, cmd, sh ou Bash sur un appareil Windows, Linux ou macOS, directement dans la console. Le compte d’exécution est choisi à chaque fois, SYSTEM ou utilisateur connecté, et le contenu de la session est enregistré pour être relu.',
    resume: 'PowerShell, cmd, sh ou Bash dans la console, session enregistrée.',
    body: [
      {
        title: 'Avec quels droits le terminal s’ouvre-t-il ?',
        body: table(['Contexte', 'Effet'], [
          ['SYSTEM', 'Compte système de l’appareil (root sous Linux et macOS) : tous les droits.'],
          ['Utilisateur connecté', 'Le terminal s’ouvre au nom de la personne connectée à l’appareil.']
        ], 'Contextes d’exécution du terminal') + prose('<p>Le contexte est choisi explicitement, sans valeur par défaut. Interpréteurs proposés : PowerShell et cmd sous Windows, sh et Bash sous Linux et macOS. Le terminal n’est pas proposé sur Android.</p>')
      },
      {
        title: 'Que garde-t-on d’une session terminal ?',
        alt: true,
        body: points([
          { icon: 'i-history', title: 'Sortie et saisies enregistrées', text: 'Ce qui s’affiche, chaque touche tapée et par qui, les redimensionnements et la fin du processus ; un bandeau « Session enregistrée » l’indique.' },
          { icon: 'i-policy', title: 'Mots de passe compris', text: 'Les saisies sont enregistrées telles qu’elles sont tapées, même quand le terminal les masque : la console le rappelle.' },
          { icon: 'i-vpn-key', title: 'Relecture réservée', text: 'Propriétaires et administrateurs relisent les sessions (vitesse 1× à 8×, vue des saisies) ; chaque relecture est elle-même consignée.' },
          { icon: 'i-sync', title: 'Activé par défaut, désactivable', text: 'Conservé aussi longtemps que le journal d’audit (365 jours par défaut, réglable par l’exploitant).' }
        ])
      },
      {
        title: 'Quand une session se ferme-t-elle ?',
        body: points([
          { icon: 'i-check-circle', title: 'Durée maximale et inactivité', text: 'Une session se ferme à sa durée maximale, ou après une longue période sans saisie.' },
          { icon: 'i-vpn-key', title: 'Droits changés', text: 'Elle se ferme aussi, au plus tard au renouvellement de l’autorisation (quelques minutes), si les droits du technicien changent : rôle, organisation, ou adresse sortie de la liste d’IP.' },
          { icon: 'i-apartment', title: 'À plusieurs', text: 'Un second technicien peut être invité dans la même session ; ses saisies portent son nom.' }
        ])
      }
    ]
  },

  'transfert-de-fichiers': {
    path: '/fonctionnalites/transfert-de-fichiers/',
    crumb: 'Transfert de fichiers',
    title: 'Transfert de fichiers à distance · PALMI',
    description: 'Parcourir les dossiers d’un appareil, envoyer et récupérer des fichiers jusqu’à 8 Gio avec empreinte SHA-256 vérifiée, sur Windows, Linux et macOS.',
    kick: 'Intervenir',
    h1: 'Transfert de fichiers : envoyer et récupérer sans quitter la fiche.',
    lede: 'Depuis la fiche d’un appareil Windows, Linux ou macOS, PALMI parcourt ses dossiers, envoie et récupère des fichiers. Chaque transfert est vérifié de bout en bout par une empreinte SHA-256.',
    resume: 'Parcourir, envoyer et récupérer des fichiers, empreinte vérifiée.',
    body: [
      {
        title: 'Que peut-on faire dans l’explorateur de fichiers ?',
        body: points([
          { icon: 'i-folder-open', title: 'Parcourir et rechercher', text: 'Navigation dans les dossiers de l’appareil, recherche, création de dossier.' },
          { icon: 'i-download', title: 'Envoyer et télécharger', text: 'Dépôt d’un fichier sur l’appareil, récupération d’un fichier de l’appareil, suppression.' },
          { icon: 'i-vpn-key', title: 'Compte du service', text: 'L’accès aux fichiers se fait avec le compte de l’agent : SYSTEM sous Windows, root sous Linux et macOS.' }
        ])
      },
      {
        title: 'Quelles sont les limites ?',
        alt: true,
        body: table(['Élément', 'Valeur'], [
          ['Taille maximale d’un transfert', '8 Gio'],
          ['Contrôle d’intégrité', 'Empreinte SHA-256 vérifiée de bout en bout'],
          ['Entrées listées par dossier', '5 000 au plus'],
          ['Systèmes', 'Windows, Linux, macOS (pas Android)'],
          ['Rôles autorisés', 'Propriétaire, administrateur, technicien']
        ], 'Limites du transfert de fichiers')
      }
    ]
  },

  scripts: {
    path: '/fonctionnalites/scripts/',
    crumb: 'Scripts',
    title: 'Scripts PowerShell et shell sur tout le parc · PALMI',
    description: 'Bibliothèque de scripts PowerShell, cmd, sh et Bash par organisation, lancés sur une sélection ou un groupe, avec sortie, code de retour et durée par appareil.',
    kick: 'Automatiser',
    h1: 'Scripts : une commande, tout un groupe, un résultat par appareil.',
    lede: 'PALMI lance un script PowerShell, cmd, sh ou Bash sur un appareil, une sélection ou un groupe, et affiche pour chaque appareil sa sortie, son code de retour et sa durée. Les scripts sont rangés dans une bibliothèque propre à chaque organisation.',
    resume: 'Bibliothèque de scripts, sortie et code de retour par appareil.',
    body: [
      {
        title: 'Comment se passe une exécution ?',
        body: points([
          { icon: 'i-receipt-long', title: 'Bibliothèque de l’organisation', text: 'Les scripts sont enregistrés une fois et réutilisés ; langages PowerShell, cmd, sh et Bash.' },
          { icon: 'i-policy', title: 'Confirmer avant d’agir', text: 'Le compte d’exécution (SYSTEM ou utilisateur connecté) est obligatoire et rappelé avec le nombre d’appareils visés avant de lancer.' },
          { icon: 'i-vpn-key', title: 'Paramètres et paramètres secrets', text: 'Les paramètres d’un script sont passés en variables d’environnement ; un paramètre peut être déclaré secret.' },
          { icon: 'i-check-circle', title: 'Résultat par appareil', text: 'Sortie, code de retour et durée ; états « délai dépassé » et « hors ligne » quand l’appareil ne répond pas.' }
        ])
      },
      {
        title: 'L’agent embarque-t-il un moteur de script ?',
        alt: true,
        body: prose('<p>Non. L’agent lance l’interpréteur du système (PowerShell, cmd, sh, Bash) : PALMI n’ajoute pas de langage de script à l’agent. Les scripts ne sont pas proposés sur Android.</p><p>Pour relancer un script à intervalle régulier, voir les <a href="/fonctionnalites/taches-planifiees/">tâches planifiées</a> ; pour une session interactive, le <a href="/fonctionnalites/terminal-a-distance/">terminal à distance</a>.</p>')
      }
    ]
  },

  'taches-planifiees': {
    path: '/fonctionnalites/taches-planifiees/',
    crumb: 'Tâches planifiées',
    title: 'Tâches planifiées : scripts récurrents sur le parc · PALMI',
    description: 'Relancer un script de la bibliothèque selon une récurrence cron et un fuseau horaire, sur une sélection ou un groupe, avec rattrapage des appareils hors ligne.',
    kick: 'Automatiser',
    h1: 'Tâches planifiées : le même script, à intervalle régulier.',
    lede: 'Une tâche planifiée PALMI relance un script de la bibliothèque selon une récurrence cron, dans le fuseau horaire choisi, sur une sélection d’appareils ou un groupe. Un appareil hors ligne au passage reçoit le script à son retour, dans le délai de rattrapage choisi.',
    resume: 'Scripts relancés selon une récurrence cron, rattrapage des appareils hors ligne.',
    body: [
      {
        title: 'Comment une tâche planifiée est-elle définie ?',
        body: table(['Réglage', 'Détail'], [
          ['Script', 'Un script de la bibliothèque de l’organisation'],
          ['Appareils visés', 'Une sélection d’appareils, ou un groupe évalué à chaque passage : un appareil ajouté au groupe est servi au passage suivant'],
          ['Récurrence', 'Expression cron (minute, heure, jour, mois, jour de la semaine), au plus un passage toutes les 5 minutes'],
          ['Fuseau horaire', 'Heures du fuseau de la tâche, changements d’heure compris'],
          ['Rattrapage', 'Un appareil éteint ou en veille au passage reçoit le script s’il revient dans ce délai'],
          ['Fenêtre de maintenance', 'Facultative : les passages respectent les plages autorisées']
        ], 'Réglages d’une tâche planifiée')
      },
      {
        title: 'Que devient chaque passage ?',
        alt: true,
        body: prose('<p>Chaque passage est une exécution ordinaire : sortie, code de retour et durée par appareil, et une trace dans le <a href="/fonctionnalites/journal-d-audit/">journal d’audit</a>.</p>')
      }
    ]
  },

  'deploiement-logiciels': {
    path: '/fonctionnalites/deploiement-logiciels/',
    crumb: 'Déploiement de logiciels',
    title: 'Déploiement de logiciels MSI, EXE, winget, .deb et .rpm · PALMI',
    description: 'Déployer des paquets MSI, EXE silencieux, winget, .deb et .rpm sur un parc Windows et Linux, dans vos fenêtres de maintenance, suivis appareil par appareil.',
    kick: 'Déployer',
    h1: 'Déploiement de logiciels : publier un paquet, suivre chaque appareil.',
    lede: 'PALMI installe un logiciel sur un ensemble d’appareils Windows ou Linux et suit le résultat appareil par appareil. Les paquets MSI, EXE silencieux, winget, .deb et .rpm sont pris en charge, et un déploiement peut attendre une fenêtre de maintenance.',
    resume: 'MSI, EXE, winget, .deb et .rpm, suivis appareil par appareil.',
    body: [
      {
        title: 'Quels types de paquets ?',
        body: table(['Type', 'Système', 'Installation'], [
          ['MSI', 'Windows', 'Fichier .msi déposé sur le serveur, installé sans interface (msiexec /qn, sans redémarrage)'],
          ['EXE silencieux', 'Windows', 'Fichier .exe déposé sur le serveur, lancé avec ses arguments silencieux'],
          ['winget', 'Windows', 'Téléchargé par l’appareil depuis la source winget, par identifiant exact'],
          ['.deb', 'Debian, Ubuntu', 'Fichier déposé sur le serveur, installé par apt-get sans interaction'],
          ['.rpm', 'Rocky Linux, AlmaLinux, Fedora', 'Fichier déposé sur le serveur, installé par dnf sans interaction']
        ], 'Types de paquets pris en charge') + prose('<p>Codes de succès par défaut : 0, et 3010 (redémarrage requis). Les paquets macOS ne sont pas proposés par la console.</p>')
      },
      {
        title: 'Comment suit-on un déploiement ?',
        alt: true,
        body: points([
          { icon: 'i-check-circle', title: 'Appareil par appareil', text: 'Chaque appareil a son état : en attente, en cours, réussi, réussi avec redémarrage requis, échec, hors ligne, annulé ou sans objet.' },
          { icon: 'i-sync', title: 'Reprendre les échecs', text: 'Les appareils à reprendre se relancent sans refaire les réussites.' },
          { icon: 'i-policy', title: 'Dans une fenêtre de maintenance', text: 'Un déploiement rattaché à une fenêtre ne démarre que dans ses plages horaires.' },
          { icon: 'i-vpn-key', title: 'Rôles autorisés', text: 'Propriétaire, administrateur et technicien.' }
        ])
      }
    ]
  },

  'correctifs-windows': {
    path: '/fonctionnalites/correctifs-windows/',
    crumb: 'Correctifs Windows',
    title: 'Correctifs Windows Update à distance · PALMI',
    description: 'Lister les correctifs Windows en attente de chaque poste (KB, classification, taille), les installer tout de suite ou à l’heure choisie, sans redémarrage imposé.',
    kick: 'Corriger',
    h1: 'Correctifs Windows : voir ce qui manque, installer à l’heure choisie.',
    lede: 'PALMI liste les correctifs Windows en attente sur chaque poste, avec leur numéro KB, leur classification et leur taille, puis les installe tout de suite ou à l’heure choisie. L’installation est suivie comme un déploiement, et l’appareil ne redémarre pas de lui-même.',
    resume: 'Correctifs en attente par poste, installés tout de suite ou planifiés.',
    body: [
      {
        title: 'Comment installer des correctifs ?',
        body: points([
          { icon: 'i-sync', title: 'Rafraîchir la liste', text: 'L’agent interroge Windows Update sur le poste ; la recherche peut prendre jusqu’à 5 minutes.' },
          { icon: 'i-check-circle', title: 'Choisir les correctifs', text: 'Sélection par numéro KB, classification et taille.' },
          { icon: 'i-system-update-alt', title: 'Installer maintenant ou plus tard', text: 'Installation immédiate ou programmée, dans une fenêtre de maintenance si besoin.' },
          { icon: 'i-policy', title: 'Pas de redémarrage imposé', text: 'Certains correctifs demandent un redémarrage : la console l’indique, l’appareil ne redémarre pas de lui-même.' }
        ])
      },
      {
        title: 'Sur quels systèmes ?',
        alt: true,
        body: prose('<p>Windows seulement. Sur Linux, les mises à jour passent par des <a href="/fonctionnalites/deploiement-logiciels/">paquets .deb ou .rpm</a> ou par des <a href="/fonctionnalites/scripts/">scripts</a>.</p>')
      }
    ]
  },

  'fenetres-de-maintenance': {
    path: '/fonctionnalites/fenetres-de-maintenance/',
    crumb: 'Fenêtres de maintenance',
    title: 'Fenêtres de maintenance pour déploiements et tâches · PALMI',
    description: 'Définir les plages horaires (jours, heure, durée, fuseau) dans lesquelles les déploiements, les correctifs et les tâches planifiées ont le droit de démarrer.',
    kick: 'Planifier',
    h1: 'Fenêtres de maintenance : agir quand le client l’a prévu.',
    lede: 'Une fenêtre de maintenance PALMI est une plage horaire récurrente dans laquelle les déploiements et les tâches planifiées qui lui sont rattachés ont le droit de démarrer. Elle se définit par jours de la semaine, heure d’ouverture, durée et fuseau horaire.',
    resume: 'Plages horaires dans lesquelles déploiements et tâches démarrent.',
    body: [
      {
        title: 'Comment une fenêtre est-elle définie ?',
        body: table(['Réglage', 'Détail'], [
          ['Jours', 'Un ou plusieurs jours de la semaine'],
          ['Heure d’ouverture', 'L’heure à laquelle la fenêtre s’ouvre'],
          ['Durée', 'De 1 à 1 440 minutes'],
          ['Fuseau horaire', 'Obligatoire : la fenêtre suit l’heure locale du client']
        ], 'Réglages d’une fenêtre de maintenance')
      },
      {
        title: 'À quoi s’applique-t-elle ?',
        alt: true,
        body: cards([
          { icon: 'i-rocket-launch', title: 'Déploiements de logiciels', text: 'Un déploiement rattaché ne démarre que dans la fenêtre.', href: '/fonctionnalites/deploiement-logiciels/' },
          { icon: 'i-system-update-alt', title: 'Correctifs Windows', text: 'L’installation programmée des correctifs suit le même principe.', href: '/fonctionnalites/correctifs-windows/' },
          { icon: 'i-sync', title: 'Tâches planifiées', text: 'Les passages d’une tâche respectent la fenêtre choisie.', href: '/fonctionnalites/taches-planifiees/' }
        ], L)
      }
    ]
  },

  'journaux-windows': {
    path: '/fonctionnalites/journaux-windows/',
    crumb: 'Journaux Windows',
    title: 'Observateur d’événements à distance (Remote Event Viewer) · PALMI',
    description: 'Observateur d’événements à distance (Remote Event Viewer) : lisez les journaux Windows d’un poste depuis PALMI, avec filtres et export. La méthode Windows aussi.',
    kick: 'Tracer',
    h1: 'Journaux Windows : l’Observateur d’événements, sans prise en main.',
    lede: 'PALMI lit les journaux d’événements Windows d’un poste depuis la console, sans ouvrir de session interactive. C’est un Observateur d’événements à distance, ou Remote Event Viewer, dans le navigateur. Le poste doit être sous Windows et en ligne.',
    resume: 'L’Observateur d’événements des postes, lu depuis la console.',
    body: [
      {
        title: 'Quels journaux peut-on lire ?',
        body: table(['Journal', 'Qui peut le lire'], [
          ['Application, System, Setup', 'Propriétaire, administrateur, technicien et lecture seule'],
          ['Autre canal, saisi par son nom (par exemple Microsoft-Windows-PowerShell/Operational)', 'Propriétaire, administrateur, technicien et lecture seule'],
          ['Security et ForwardedEvents (événements transférés)', 'Propriétaire et administrateur seulement']
        ], 'Journaux Windows lisibles depuis la console') + prose('<p>Une organisation peut aussi désactiver la lecture des journaux pour tous ses membres.</p>')
      },
      {
        title: 'Comment retrouver un événement ?',
        body: table(['Filtre', 'Ce que vous choisissez'], [
          ['Niveau', 'Critique, Erreur, Avertissement, Information ou Détaillé ; un ou plusieurs'],
          ['Source', 'Le programme qui a écrit l’événement, par exemple Service Control Manager'],
          ['Identifiant', 'Le numéro de l’événement, par exemple 7036'],
          ['Dates', 'Depuis une date, jusqu’à une date'],
          ['Raccourci', 'Les erreurs et événements critiques des dernières 24 heures']
        ], 'Filtres des journaux') + prose('<p>Une recherche accepte 20 sources et identifiants au total. Les événements s’affichent du plus récent au plus ancien, 50 au plus par page. Vous passez ensuite aux plus anciens. Un clic sur un événement montre son message et son XML d’origine.</p>')
      },
      {
        title: 'Comment les journaux sont-ils lus ?',
        body: points([
          { icon: 'i-sync', title: 'À la demande', text: 'L’agent installé sur le poste lit les événements quand vous les consultez. Le serveur ne les stocke pas.' },
          { icon: 'i-computer', title: 'Par l’agent', text: 'L’agent ouvre lui-même la connexion vers le serveur. Vous ne saisissez pas de mot de passe Windows.' },
          { icon: 'i-download', title: 'Export CSV ou JSON', text: 'L’export reprend vos filtres, au-delà de la page affichée, jusqu’à 10 000 événements. Un export trop lourd ou trop long est refusé : resserrez alors les filtres.' }
        ])
      },
      {
        title: 'Que garde le journal d’audit ?',
        body: table(['Action', 'Inscrite au journal d’audit'], [
          ['Consulter Security ou ForwardedEvents', 'Oui : lecture réussie, échouée ou refusée'],
          ['Exporter un journal', 'Oui : export réussi ou échoué'],
          ['Consulter à l’écran un autre journal', 'Non']
        ], 'Traces des journaux Windows') + prose(`<p>Le ${a('/fonctionnalites/journal-d-audit/', 'journal d’audit')} est réservé au propriétaire et aux administrateurs de l’organisation.</p>`)
      },
      {
        title: 'Quelles sont les limites ?',
        body: points([
          { icon: 'i-sync', title: 'Poste en ligne', text: 'Si le poste est éteint ou déconnecté, ses journaux ne sont pas lisibles.' },
          { icon: 'i-computer', title: 'Windows seulement', text: 'La fonction n’existe pas pour Linux, macOS ni Android.' },
          { icon: 'i-policy', title: 'Ni collecte, ni alerte', text: 'PALMI ne rassemble pas les journaux du parc et ne prévient pas quand un événement survient.' }
        ])
      },
      {
        title: 'Et avec les outils de Windows ?',
        body: prose(`<p>Windows sait lire les journaux d’un autre ordinateur, sans rien acheter. Sur un réseau local ou un domaine, cela convient très bien.</p>
<ul>
<li><strong>Observateur d’événements</strong> : la commande ${a('https://learn.microsoft.com/fr-fr/host-integration-server/core/how-to-select-computers-in-event-viewer1', '« Se connecter à un autre ordinateur »')}.</li>
<li><strong>wevtutil</strong>, en ligne de commande : ${a('https://learn.microsoft.com/fr-fr/windows-server/administration/windows-commands/wevtutil', 'l’option <code>/r</code>')} désigne l’ordinateur distant.</li>
<li><strong>PowerShell</strong> : ${a('https://learn.microsoft.com/fr-fr/powershell/module/microsoft.powershell.diagnostics/get-winevent', '<code>Get-WinEvent -ComputerName</code>')}, un ordinateur à la fois.</li>
</ul>
<p>À prévoir :</p>
<ul>
<li>votre ordinateur doit joindre l’autre par le réseau ;</li>
<li>sur l’ordinateur distant, le pare-feu doit autoriser la ${a('https://learn.microsoft.com/fr-fr/windows/win32/wes/accessing-remote-computers', '« Gestion du journal des événements à distance »')} ;</li>
<li>le compte utilisé doit avoir des droits sur cet ordinateur ;</li>
<li>pour le journal Security, il faut ${a('https://learn.microsoft.com/fr-fr/windows/win32/eventlog/event-logging-security', 'le droit de gérer l’audit et le journal de sécurité')}.</li>
</ul>`)
      }
    ]
  },

  'journal-d-audit': {
    path: '/fonctionnalites/journal-d-audit/',
    crumb: 'Journal d’audit',
    title: 'Journal d’audit : qui a fait quoi, sur quel poste · PALMI',
    description: 'Journal d’audit en ajout seul, par organisation : chaque action, réussite ou échec, avec son auteur, sa cible et sa date. Filtres et rétention réglable.',
    kick: 'Tracer',
    h1: 'Journal d’audit : qui a fait quoi, sur quel poste, et quand.',
    lede: 'PALMI inscrit chaque action dans un journal d’audit propre à l’organisation : son auteur, sa cible, son résultat et sa date, réussites comme échecs. L’entrée est écrite dans la même transaction que l’action, et le journal est en ajout seul.',
    resume: 'Chaque action, réussite ou échec, avec auteur, cible et date.',
    body: [
      {
        title: 'Qu’est-ce qui rend ce journal fiable ?',
        body: points([
          { icon: 'i-history', title: 'Même transaction que l’action', text: 'Une action sans trace n’est pas validée : l’entrée d’audit s’écrit avec elle.' },
          { icon: 'i-policy', title: 'Ajout seul', text: 'Un déclencheur en base refuse toute modification ou suppression ; seule la purge de rétention supprime les entrées anciennes.' },
          { icon: 'i-apartment', title: 'Deux journaux', text: 'Un journal par organisation, et un journal de l’instance pour les actions de l’exploitant.' },
          { icon: 'i-check-circle', title: 'Réussites et échecs', text: 'Une connexion refusée ou une action interdite est consignée au même titre qu’une action réussie.' }
        ])
      },
      {
        title: 'Comment le consulter ?',
        alt: true,
        body: table(['Élément', 'Détail'], [
          ['Filtres', 'Famille d’action, acteur, cible, résultat, dates ; filtre dédié aux agents IA'],
          ['Qui le lit', 'Propriétaire et administrateur de l’organisation'],
          ['Sessions liées', 'Les sessions terminal enregistrées se relisent depuis le journal'],
          ['Consultations', 'La simple consultation n’est en général pas inscrite, par exemple la lecture à l’écran d’un journal Windows autre que Security ou ForwardedEvents'],
          ['Conservation', '365 jours par défaut, réglable par l’exploitant'],
          ['Export', 'Pas d’export du journal d’audit à ce jour']
        ], 'Consultation du journal d’audit')
      }
    ]
  },

  'agents-ia': {
    path: '/fonctionnalites/agents-ia/',
    crumb: 'Agents IA',
    title: 'Agents IA et serveur MCP, sous contrôle humain · PALMI',
    description: 'Brancher un assistant IA compatible MCP sur PALMI : lecture du parc, scripts proposés puis validés par un humain dans la console. Désactivé par défaut.',
    kick: 'Automatiser',
    h1: 'Agents IA : l’assistant propose, un humain valide.',
    lede: 'PALMI expose un serveur MCP qui permet à un assistant IA de lire le parc d’une organisation : appareils, inventaire, journaux, exécutions, déploiements, audit. Un agent IA peut proposer un script, mais rien ne s’exécute sans la validation d’un humain dans la console. La fonction est désactivée par défaut.',
    resume: 'Un assistant IA lit le parc et propose ; un humain valide.',
    body: [
      {
        title: 'Comment l’accès est-il ouvert ?',
        body: points([
          { icon: 'i-dns', title: 'Coupé par défaut, deux fois', text: 'Le serveur MCP est coupé par défaut côté exploitant, et l’accès IA est désactivé par défaut dans chaque organisation.' },
          { icon: 'i-vpn-key', title: 'Connexion OAuth avec consentement', text: 'Le client MCP (par exemple Claude Code, claude.ai ou ChatGPT) se connecte par OAuth 2.1 après un écran de consentement.' },
          { icon: 'i-apartment', title: 'Limité à l’organisation active', text: 'Les requêtes de l’agent IA ne portent que sur l’organisation choisie.' }
        ])
      },
      {
        title: 'Que peut faire un agent IA ?',
        alt: true,
        body: table(['Action', 'Contrôle'], [
          ['Lire le parc', 'Appareils, inventaire, logiciels, correctifs, journaux, scripts, exécutions, déploiements, fenêtres, paquets, audit'],
          ['Proposer un script', 'Rien ne s’exécute sans validation humaine dans la console ; une proposition expire après 15 minutes ; valider demande une connexion récente ou un code à usage unique'],
          ['Dépannage visuel', 'Session de 5 à 30 minutes, suivie en direct, arrêt immédiat ; une personne doit l’accepter dans la console avant qu’elle démarre ; sans Ctrl+Alt+Suppr ni presse-papiers'],
          ['Traçabilité', 'Les actions des agents IA sont filtrables dans le journal d’audit']
        ], 'Actions possibles d’un agent IA')
      },
      {
        title: 'Est-ce payant ?',
        body: prose(`<p><strong>${MENTION_MCP.fr.inclus}</strong> ${MENTION_MCP.fr.fournisseur} <a href="/tarifs/">Voir les tarifs</a>.</p>`)
      }
    ]
  },

  msp: {
    menu: 'MSP',
    path: '/msp/',
    crumb: 'Prestataires et MSP',
    title: 'PALMI pour les prestataires et MSP · Organisations cloisonnées',
    description: 'Avec PALMI, un MSP administre les parcs de tous ses clients dans une console : une organisation cloisonnée par client, quatre rôles, audit et réglages par organisation.',
    kick: 'Prestataires et MSP',
    h1: 'Plusieurs clients, une seule console.',
    lede: 'Avec PALMI, un prestataire informatique ou un MSP administre les parcs de tous ses clients depuis une seule console : une organisation par client, cloisonnée, avec ses membres, ses rôles, ses réglages et son journal d’audit. L’étanchéité entre organisations est vérifiée par un test à chaque intégration continue.',
    resume: 'Une organisation cloisonnée par client, rôles et audit par organisation.',
    ctas: [{ href: LIENS.installation, text: 'Installer PALMI', primary: true }, { href: '/securite/', text: 'Voir la sécurité' }],
    body: [
      {
        title: 'Comment les clients sont-ils séparés ?',
        body: points([
          { icon: 'i-apartment', title: 'Une organisation par client', text: 'Appareils, groupes, scripts, paquets, journaux et audit appartiennent à une organisation ; une organisation ne voit jamais sa voisine.' },
          { icon: 'i-policy', title: 'Filtrage dans la couche d’accès aux données', text: 'Chaque requête porte une organisation, et le filtre s’applique au plus près de la base, pas seulement dans l’interface.' },
          { icon: 'i-check-circle', title: 'Testé à chaque intégration', text: 'Un test d’étanchéité crée deux organisations et une ressource de chaque type : toute lecture ou écriture croisée doit échouer. Une table oubliée par le test le fait échouer.' }
        ])
      },
      {
        title: 'Qui peut faire quoi dans une organisation ?',
        alt: true,
        body: table(['Rôle', 'Droits'], [
          ['Propriétaire', 'Tout, facturation comprise'],
          ['Administrateur', 'Tout sauf la facturation : membres, audit, liste d’IP, journal Security, réglages'],
          ['Technicien', 'Voir le parc, terminal, bureau à distance, fichiers, scripts, paquets, correctifs, journaux (hors Security), jetons d’enrôlement'],
          ['Lecture seule', 'Voir les appareils et lire les journaux (hors Security)']
        ], 'Rôles d’une organisation') + prose('<p>Les membres sont invités par courriel (invitation valable 7 jours) ; il n’y a pas d’inscription libre. Un même compte peut appartenir à plusieurs organisations, avec un rôle dans chacune.</p>')
      },
      {
        title: 'Que règle-t-on client par client ?',
        body: cards([
          { icon: 'i-policy', title: 'Fonctionnalités', text: 'Couper la prise en main, le terminal, les scripts, les fichiers, les paquets et correctifs ou les journaux pour toute une organisation.' },
          { icon: 'i-vpn-key', title: 'Liste d’IP', text: 'La console et son API ne répondent qu’aux adresses listées pour l’organisation.' },
          { icon: 'i-history', title: 'Enregistrement du terminal', text: 'Activé par défaut, désactivable par organisation.' },
          { icon: 'i-screen-share', title: 'Consentement', text: 'Demander, notifier ou rien, par groupe d’appareils.' },
          { icon: 'i-download', title: 'Page de téléchargement Android', text: 'Un lien permanent par organisation, protégé par mot de passe si besoin.' },
          { icon: 'i-policy', title: 'Accès des agents IA', text: 'Désactivé par défaut, ouvert organisation par organisation.' }
        ], L)
      },
      {
        title: 'Comment démarrer un nouveau client ?',
        alt: true,
        body: prose('<p>L’administrateur de l’instance crée l’organisation et invite ses membres ; un jeton d’enrôlement et une commande d’installation suffisent ensuite pour chaque appareil, sans réglage réseau chez le client. Voir <a href="/fonctionnalites/agent/">l’agent et l’enrôlement</a>.</p>')
      }
    ]
  },

  securite: {
    path: '/securite/',
    crumb: 'Sécurité',
    title: 'Sécurité de PALMI : connexion sortante, TLS épinglé, audit',
    description: 'Comment PALMI protège le parc : connexion ouverte par l’agent, TLS 1.3 épinglé, double authentification, liste d’IP, journal d’audit en ajout seul, code ouvert.',
    kick: 'Sécurité',
    h1: 'Un agent qui tourne en SYSTEM doit pouvoir se lire.',
    lede: 'L’agent PALMI ouvre lui-même une connexion chiffrée vers votre serveur : aucun port n’est ouvert chez le client. Il n’accepte que le certificat épinglé à l’installation, chaque action passe par un compte authentifié et laisse une trace dans le journal d’audit, et le code de l’agent est public.',
    resume: 'Connexion sortante, TLS épinglé, double authentification, audit.',
    body: [
      {
        title: 'Comment l’agent se connecte-t-il au serveur ?',
        body: table(['Mécanisme', 'Ce que fait PALMI'], [
          ['Sens de la connexion', 'L’agent ouvre une connexion sortante vers le serveur (en général sur le port 443) ; il n’ouvre aucun port en écoute sur l’appareil'],
          ['Chiffrement', 'TLS 1.3'],
          ['Vérification du serveur', 'L’agent n’accepte que le certificat dont l’empreinte SHA-256 a été épinglée à l’installation, sans consulter d’autorité de certification ; un proxy qui réémet les certificats fait échouer la connexion'],
          ['Identité de l’agent', 'Authentification par signature Ed25519 avec protection contre le rejeu ; la clé privée ne quitte jamais l’appareil'],
          ['Jeton d’enrôlement', 'Affiché une seule fois, conservé par son empreinte, jamais passé en argument de commande']
        ], 'Connexion entre l’agent et le serveur') + prose('<p>Le relais du bureau et du terminal n’ajoute pas de chiffrement de bout en bout entre le navigateur et l’agent : chaque tronçon est chiffré, le serveur relaie.</p>')
      },
      {
        title: 'Comment l’accès à la console est-il protégé ?',
        alt: true,
        body: points([
          { icon: 'i-vpn-key', title: 'Double authentification', text: 'Application d’authentification (TOTP) et codes de secours.' },
          { icon: 'i-apartment', title: 'Comptes sur invitation', text: 'Pas d’inscription libre ; mot de passe de 12 caractères au moins, adresse vérifiée, limitation des tentatives.' },
          { icon: 'i-policy', title: 'Liste d’IP par organisation', text: 'IPv4 et IPv6, plages CIDR, expiration facultative ; chaque modification est journalisée.' },
          { icon: 'i-check-circle', title: 'Rôles', text: 'Quatre rôles par organisation, décidés en un seul point du serveur.' }
        ])
      },
      {
        title: 'Comment les actions sont-elles tracées ?',
        body: cards([
          { icon: 'i-history', title: 'Journal d’audit', text: 'En ajout seul, écrit dans la même transaction que l’action, réussites et échecs.', href: '/fonctionnalites/journal-d-audit/' },
          { icon: 'i-terminal', title: 'Sessions terminal enregistrées', text: 'Sortie et saisies, relues par les seuls propriétaires et administrateurs.', href: '/fonctionnalites/terminal-a-distance/' },
          { icon: 'i-screen-share', title: 'Consentement à la prise en main', text: 'Demander, notifier ou rien, réglé par groupe d’appareils.', href: '/fonctionnalites/bureau-a-distance/' }
        ], L)
      },
      {
        title: 'Les binaires de l’agent sont-ils signés ?',
        alt: true,
        body: table(['Système', 'État'], [
          ['Windows', 'Signé en Authenticode par Azure Artifact Signing, éditeur PULSE MyIT, avec horodatage, depuis la version 0.14 ; la réputation SmartScreen s’acquiert avec le temps'],
          ['macOS', 'Signé par un certificat interne stable, sans Developer ID ni notarisation : Gatekeeper avertit à la première ouverture'],
          ['Linux', 'Non signé à ce jour'],
          ['Tous', 'La console affiche l’empreinte SHA-256 du binaire, à vérifier sur l’appareil']
        ], 'Signature des binaires de l’agent')
      },
      {
        title: 'Comment signaler une vulnérabilité ?',
        id: 'vulnerabilite',
        body: prose(`<p><strong>N’ouvrez pas d’issue publique.</strong> Utilisez le ${a(LIENS.signalement, 'signalement privé de GitHub')} ou écrivez à <a href="mailto:${LIENS.courriel}">${LIENS.courriel}</a>. Accusé de réception sous 5 jours ouvrés ; l’avis de sécurité paraît avec la version corrigée. Seule la dernière version publiée reçoit les correctifs de sécurité. Détails : ${a(LIENS.securite, 'politique de sécurité')}.</p>`)
      }
    ]
  },

  'open-source': {
    path: '/open-source/',
    crumb: 'Code ouvert',
    menu: 'Open source',
    title: 'PALMI, logiciel libre sous AGPL-3.0, agent compris',
    description: 'PALMI est un logiciel libre sous licence AGPL-3.0, agent compris : aucune fonction réservée, auto-hébergement sans compte tiers, et ce que PALMI ne fait pas.',
    kick: 'Code ouvert',
    h1: 'Le parc se lit. Le code aussi.',
    lede: 'PALMI est un logiciel libre publié sous licence GNU AGPL-3.0, agent compris. La version libre est la version complète : aucune fonction n’est réservée à une offre payante, et l’auto-hébergement ne demande aucun compte tiers.',
    resume: 'AGPL-3.0, agent compris, aucune fonction réservée.',
    ctas: [{ href: LIENS.code, text: 'Voir le code source', primary: true }, { href: '/documentation/', text: 'Installer pas à pas' }],
    body: [
      {
        title: 'Pourquoi un code ouvert ?',
        body: prose('<p>L’agent tourne avec les droits SYSTEM (ou root) sur chaque appareil : c’est le composant le plus privilégié du parc. Que son code soit lisible est la seule façon de répondre à un client qui demande ce que fait exactement le binaire qu’on lui installe.</p>')
      },
      {
        title: 'Que dit la licence ?',
        alt: true,
        body: table(['Point', 'Réponse'], [
          ['Licence', `GNU Affero General Public License, version 3 seulement (${a(LIENS.licence, 'AGPL-3.0-only')})`],
          ['Périmètre', 'Agent, services serveur, console et ce site'],
          ['Fonctions réservées', 'Aucune : pas d’open-core, pas d’édition entreprise, pas de fonction payante'],
          ['Ce qui est vendu', 'L’offre hébergée par Pulse myIT (pas encore ouverte), le support du libre, et les prestations prévues par la commande (migration, installation des agents, formation…), pour qui le souhaite'],
          ['Marques', 'Le nom PALMI et le logo ne sont pas concédés par la licence'],
          ['Composants tiers', `Listés dans le fichier ${a(LIENS.notice, 'NOTICE')}`]
        ], 'Licence de PALMI')
      },
      {
        title: 'Qu’est-ce que PALMI ne fait pas ?',
        body: points([
          { icon: 'i-policy', title: 'Pas de supervision ni d’alertes', text: 'Ni ticketing ni CMDB non plus, ni sauvegarde ou antivirus managés.' },
          { icon: 'i-computer', title: 'Ni Intel AMT, ni agent iOS', text: 'Pas de gestion hors bande ; iOS et iPadOS ne sont pas pris en charge.' },
          { icon: 'i-screen-share', title: 'Pas d’application de bureau pour le technicien', text: 'Tout se fait dans la console web.' },
          { icon: 'i-terminal', title: 'Pas de moteur de script dans l’agent', text: 'L’agent lance l’interpréteur du système.' }
        ])
      },
      {
        title: 'Comment contribuer ?',
        alt: true,
        body: prose(`<p>Le ${a(LIENS.contribuer, 'guide de contribution')} décrit la marche : une issue d’abord, des tests dans chaque contribution, des messages de commit au format Conventional Commits. Les contributions sont publiées sous AGPL-3.0. Pour exécuter le code vous-même, suivez la <a href="/documentation/">documentation d’auto-hébergement</a>. Les vulnérabilités se signalent en privé : voir <a href="/securite/#vulnerabilite">la page Sécurité</a>.</p>`)
      }
    ]
  },

  hebergement: {
    path: '/hebergement/',
    crumb: 'Hébergement',
    title: 'Héberger PALMI : sur votre serveur ou hébergé pour vous',
    description: 'Installer PALMI sur votre serveur Linux avec Docker Compose, sans compte tiers, ou confier l’hébergement à Pulse myIT : le même logiciel libre dans les deux cas.',
    kick: 'Hébergement',
    h1: 'Chez vous, ou hébergé pour vous.',
    lede: 'PALMI s’installe dès maintenant sur votre propre serveur Linux avec Docker Compose, sans compte tiers. L’offre hébergée, dont l’hébergement en France par Pulse myIT est prévu, n’est pas encore ouverte : une liste d’attente permet d’être prévenu. C’est le même logiciel libre dans les deux cas, avec les mêmes fonctions.',
    resume: 'Auto-hébergement sous Docker Compose dès maintenant ; offre hébergée par Pulse myIT bientôt.',
    ctas: [{ href: LIENS.installation, text: 'Guide d’installation', primary: true }, { href: '#offre-hebergee', text: 'Offre hébergée' }],
    body: [
      {
        title: 'Que faut-il pour héberger PALMI soi-même ?',
        id: 'auto-hebergement',
        body: table(['Élément', 'Prérequis'], [
          ['Serveur', 'Linux, amd64 ou arm64 ; 2 vCPU et 4 Go de mémoire pour une centaine d’agents'],
          ['Logiciels', 'Docker Engine 27 ou plus récent, Docker Compose v2'],
          ['Réseau', 'Seuls les ports 80 et 443 entrants ; deux noms DNS, pour la console et pour les agents'],
          ['Certificats', 'Obtenus automatiquement (ACME)'],
          ['Courriel', 'Serveur SMTP facultatif'],
          ['Services', 'PostgreSQL, le serveur PALMI, la console et le proxy Caddy, lancés par Docker Compose'],
          ['Images', 'Publiées pour amd64 sur un registre public, sans compte ; sur un serveur arm64, construites sur place']
        ], 'Prérequis de l’auto-hébergement') + prose(`<p>L’installation se fait en ligne de commande, sans secret en argument ; sauvegarde et restauration sont documentées. Voir la ${a('/documentation/', 'documentation d’auto-hébergement pas à pas')}, et ${a(LIENS.installationDepot, 'le guide d’installation et d’exploitation')} du dépôt pour le détail.</p>`)
      },
      {
        title: 'Comment obtenir l’agent ?',
        id: 'agent',
        alt: true,
        body: prose(`<p>Les appareils reçoivent l’agent depuis la console : à l’enrôlement, elle propose le fichier et la commande d’installation du système choisi, parmi les versions que l’administrateur de l’instance y a publiées. Pour une instance auto-hébergée, les binaires de chaque version (depuis la 0.16.0) sont publiés en accès libre, sans compte, avec leurs empreintes SHA-256, sur la plateforme de livraison de Pulse myIT ; l’administrateur les publie ensuite dans sa console. Leur adresse est dans le ${a(LIENS.installation, 'guide d’installation')}, ou sur demande à <a href="mailto:${LIENS.courriel}">${LIENS.courriel}</a>. Voir <a href="/fonctionnalites/agent/">l’agent et l’enrôlement</a>.</p>`)
      },
      {
        title: 'Que comprendra l’offre hébergée ?',
        id: 'offre-hebergee',
        body: table(['Point', 'Offre hébergée par Pulse myIT'], [
          ['Logiciel', 'Le même logiciel libre, avec les mêmes fonctions'],
          ['Service', 'Hébergement et mises à jour ; migration, installation des agents, formation et assistance particulière seulement si la commande les prévoit'],
          ['Hébergement', 'Hébergement en France prévu ; le fournisseur et le périmètre des données seront confirmés avant l’ouverture.'],
          ['Disponibilité', `Pas encore ouverte : liste d’attente ; tarifs prévus dès ${eur(T.cloud.mensuel, L)} HT par appareil et par mois (<a href="/tarifs/">Tarifs</a>)`],
          ['Commande', 'Sur devis, pour les clients professionnels ; pas de souscription en ligne'],
          ['Contrat', 'Conditions contractuelles et modalités de renouvellement communiquées avant l’ouverture'],
          ['Assistance', 'Jours ouvrés, de 9 h à 18 h, sans délai d’intervention garanti'],
          ['Conditions', `Voir les <a href="/juridique/cgv.html">conditions générales de vente</a>`]
        ], 'Offre hébergée') + prose(`<p>Rejoignez la liste d’attente pour être prévenu de l’ouverture.</p>
<p class="ctas">${boutonsAttente(L)}</p>`)
      },
      {
        title: 'Peut-on passer de l’un à l’autre ?',
        alt: true,
        body: prose('<p>C’est le même logiciel des deux côtés. En fin de contrat hébergé, les conditions générales de vente prévoient la remise des données exportables aux formats existants : la liste des appareils en CSV, et les journaux d’événements Windows en CSV ou JSON, appareil par appareil. Le journal d’audit, les enregistrements de terminal et l’inventaire détaillé ne s’exportent pas.</p>')
      }
    ]
  },

  tarifs: {
    path: '/tarifs/',
    crumb: 'Tarifs',
    title: 'Tarifs de PALMI : libre gratuit dès maintenant, SaaS à venir',
    description: `PALMI auto-hébergé est gratuit et illimité dès maintenant. Le SaaS, prévu dès ${eur(T.cloud.mensuel, L)} HT par appareil et par mois, ouvre sur liste d’attente.`,
    kick: 'Tarifs',
    h1: 'Gratuit chez vous dès maintenant, en SaaS bientôt.',
    lede: `PALMI auto-hébergé, sous licence AGPL-3.0, est disponible dès maintenant : gratuit, illimité, toutes les fonctions incluses. Le SaaS, dont l’hébergement en France par Pulse myIT est prévu, n’est pas encore ouvert ; ses tarifs prévus partent de ${eur(T.cloud.mensuel, L)} HT par appareil et par mois. Une liste d’attente est ouverte.`,
    resume: `Libre auto-hébergé gratuit dès maintenant ; SaaS prévu dès ${eur(T.cloud.mensuel, L)} HT par appareil et par mois.`,
    ctas: [{ href: LIENS.installation, text: 'Installer PALMI chez soi', primary: true }, { href: bouton('listeAttente', L), text: 'Demander à rejoindre la liste d’attente SaaS' }],
    body: [
      {
        title: 'Qu’est-ce qui est disponible maintenant ?',
        body: table(['Offre', 'Prix HT', 'Conditions'], [
          ['Libre (auto-hébergé)', 'Gratuit', 'Illimité, sur votre serveur, licence AGPL-3.0, toutes les fonctions'],
          ['Support du libre', `${T.support.map((n) => eur(n.prix, L)).join(' ou ')} par mois et par instance`, 'Pour une instance auto-hébergée (<a href="#support">contenu des deux niveaux</a>)']
        ], 'Offres disponibles') + prose(`<p>Le libre s’installe sans nous : voir le ${a(LIENS.installation, 'guide d’installation')} et la page <a href="/hebergement/">Hébergement</a>.</p>`)
      },
      {
        title: 'Que contient le support du libre ?',
        id: 'support',
        body: prose(`<p>${SUPPORT.fr.gratuit}</p>`) + niveauxSupport(L) + prose(`<p>${SUPPORT.fr.limites}</p>`) + `\n<p class="vsnote">${SUPPORT.fr.note}</p>`
      },
      {
        title: 'Tarifs prévus à l’ouverture du SaaS',
        id: 'saas',
        body: table(['Offre', 'Prix HT prévu', 'Conditions prévues'], [
          ['SaaS', `${eur(T.cloud.mensuel, L)} par appareil et par mois`, 'Dès 1 appareil, sans minimum'],
          ['SaaS, paiement annuel', `${eur(T.cloud.annuel, L)} par appareil et par mois`, 'Montant par mois, avec paiement annuel'],
          [`SaaS, de ${T.cloud.palier.de} à ${T.cloud.palier.a} appareils`, `${eur(T.cloud.palier.mensuel, L)} par appareil et par mois ; ${eur(T.cloud.palier.annuel, L)} en paiement annuel`, `Pour chaque appareil au-delà du ${T.cloud.palier.de - 1}e (progressif) ; sur devis au-delà de ${T.cloud.devisAuDela}`]
        ], 'Tarifs prévus du SaaS, prix hors taxes') + prose('<p>Le SaaS n’est pas encore ouvert : ces prix sont ceux prévus à son ouverture, hors taxes. Migration, installation des agents, formation et assistance particulière restent sur devis.</p>')
      },
      {
        title: 'Qu’est-ce qui est inclus ?',
        body: points([
          { icon: 'i-apartment', title: 'Utilisateurs illimités', text: 'Autant de techniciens que nécessaire, sans coût par utilisateur.' },
          { icon: 'i-check-circle', title: 'Toutes les fonctions', text: 'Aucune fonction réservée, en auto-hébergement comme en SaaS.' },
          { icon: 'i-policy', title: 'Agents IA illimités, votre IA en MCP', text: 'Votre propre IA se branche par MCP, sans surcoût.' },
          { icon: 'i-dns', title: 'Hébergement en France prévu', text: 'Le fournisseur et le périmètre des données seront confirmés avant l’ouverture.' }
        ]) + prose(`<p><strong>${MENTION_MCP.fr.inclus}</strong> Valable pour toutes les offres : libre auto-hébergé, SaaS et support. ${MENTION_MCP.fr.fournisseur} <a href="/fonctionnalites/agents-ia/">Voir la page Agents IA</a>.</p>`)
      },
      {
        title: 'Combien pour mon parc, en SaaS ?',
        body: table(['Appareils', 'Paiement mensuel, HT par mois', 'Paiement annuel, HT par mois'], T.exemples.map((n) => [String(n), eur(mensuelCloud(n), L), eur(mensuelCloud(n, true), L)]), 'Exemples de prix mensuels prévus') + prose(`<p>Calcul : les ${T.cloud.palier.de - 1} premiers appareils à ${eur(T.cloud.mensuel, L)} (${eur(T.cloud.annuel, L)} en annuel), chacun des suivants à ${eur(T.cloud.palier.mensuel, L)} (${eur(T.cloud.palier.annuel, L)} en annuel).</p>`)
      },
      {
        title: 'Comment être prévenu de l’ouverture ?',
        id: 'liste-attente',
        body: prose('<p>Rejoignez la liste d’attente : nous vous écrirons à l’ouverture du SaaS.</p>') + formulaireTarifs('listeAttente', L)
      },
      {
        title: 'Une question, un devis ?',
        id: 'nous-contacter',
        body: prose('<p>Pour le support de PALMI auto-hébergé ou une prestation ponctuelle, contactez-nous pour obtenir un devis, sans souscription en ligne. L’annexe « Support PALMI » jointe au devis de support précise les services inclus et leurs conditions.</p>') + formulaireTarifs('contact', L)
      }
    ]
  },

  faq: {
    menu: 'FAQ',
    path: '/faq/',
    crumb: 'Questions fréquentes',
    title: 'Questions fréquentes sur PALMI',
    description: 'PALMI est-il gratuit, faut-il ouvrir un port chez le client, quels systèmes, l’utilisateur est-il prévenu : les réponses courtes aux questions fréquentes.',
    kick: 'Questions fréquentes',
    h1: 'Questions fréquentes sur PALMI.',
    lede: 'PALMI est une console libre (AGPL-3.0) d’administration et de prise en main à distance, pensée pour administrer les postes de plusieurs clients depuis un seul endroit. Voici les réponses courtes aux questions les plus fréquentes, avec un lien vers le détail.',
    resume: 'Réponses courtes : prix, réseau, systèmes, consentement, sécurité.',
    faq: [
      {
        titre: 'Choisir un RMM',
        questions: [
          { q: 'Quel RMM open source pour un MSP ?', a: '<p>PALMI est un RMM open source (AGPL-3.0, agent compris) pensé pour les prestataires informatiques : une organisation cloisonnée par client, avec ses membres, ses rôles, ses réglages et son journal d’audit, administrées depuis une seule console. Il ne fait ni supervision ni alertes, ni ticketing : ces besoins restent à couvrir par d’autres outils. <a href="/msp/">Prestataires et MSP</a>.</p>' },
          { q: 'Existe-t-il une alternative auto-hébergée à TeamViewer ?', a: '<p>PALMI s’héberge sur votre propre serveur Linux (Docker Compose) et prend la main sur l’écran d’appareils Windows, Linux, macOS ou Android depuis le navigateur, sans logiciel à installer côté technicien ; le consentement de l’utilisateur se règle par groupe. Ce n’est pas un clone : pas d’application de bureau pour le technicien, pas d’agent iOS, et le relais du bureau ne chiffre pas de bout en bout entre le navigateur et l’agent. <a href="/comparatifs/palmi-vs-teamviewer/">PALMI vs TeamViewer</a>.</p>' },
          { q: 'Existe-t-il un RMM libre français, hébergé en France ?', a: '<p>PALMI est un logiciel libre (AGPL-3.0) édité par Pulse myIT, société basée à Clisson, en Loire-Atlantique. En auto-hébergement, le serveur est le vôtre : il est en France si vous l’y placez. L’offre hébergée par Pulse myIT, dont l’hébergement en France est prévu, n’est pas encore ouverte ; une liste d’attente permet d’être prévenu. <a href="/hebergement/">Hébergement</a>.</p>' }
        ]
      },
      {
        titre: 'Le produit',
        questions: [
          { q: 'Qu’est-ce que PALMI ?', a: '<p>PALMI est une console web libre d’administration et de prise en main à distance du parc : bureau et terminal à distance, scripts, déploiements de logiciels, correctifs et journaux Windows, journal d’audit. Un agent installé sur chaque appareil la relie au serveur. <a href="/fonctionnalites/">Toutes les fonctionnalités</a>.</p>' },
          { q: 'PALMI est-il un RMM ?', a: `<p>Oui : PALMI est un RMM open source (AGPL-3.0), une console web d’administration et de prise en main à distance des postes et serveurs, pour les prestataires informatiques (MSP) et les services informatiques. Il ne couvre ni ticketing, ni supervision ou alertes. ${a('/fonctionnalites/', 'Fonctionnalités')}.</p>` },
          { q: 'Comment installer PALMI ?', a: `<p>Sur un serveur Linux avec Docker : le script install.sh tire les images publiques, démarre la pile et crée le premier administrateur. Il faut deux noms DNS et les ports 80 et 443 ouverts. Ensuite, un agent s’installe sur chaque appareil Windows, Linux, macOS ou Android avec un jeton d’enrôlement. ${a(LIENS.installation, 'Installation pas à pas')}.</p>` },
          { q: 'PALMI est-il gratuit ?', a: `<p>Le logiciel est libre, sous AGPL-3.0, et s’héberge soi-même gratuitement, sans limite, sans fonction payante ni compte tiers. Le SaaS, dont l’hébergement en France par Pulse myIT est prévu, n’est pas encore ouvert : ses tarifs prévus partent de ${eur(T.cloud.mensuel, L)} HT par appareil et par mois, avec une liste d’attente. Le support du libre et les prestations (migration, installation, formation) sont payants. <a href="/tarifs/">Tarifs</a>.</p>` },
          { q: 'Qu’est-ce que PALMI ne fait pas ?', a: '<p>Ni ticketing, ni CMDB, ni supervision ou alertes, ni sauvegarde ou antivirus managés, ni Intel AMT, ni application de bureau pour le technicien, ni agent iOS. <a href="/open-source/">Code ouvert</a>.</p>' },
          { q: 'Pour combien d’appareils ?', a: '<p>PALMI est conçu pour une centaine d’agents par instance, et doit en tenir un millier sans réécriture. Un serveur de 2 vCPU et 4 Go de mémoire suffit pour une centaine d’agents.</p>' }
        ]
      },
      {
        titre: 'Le réseau et les systèmes',
        questions: [
          { q: 'Faut-il ouvrir un port chez le client ?', a: '<p>Non. L’agent ouvre une connexion sortante vers le serveur, en général sur le port 443, et n’ouvre aucun port en écoute sur l’appareil. <a href="/securite/">Sécurité</a>.</p>' },
          { q: 'Quels systèmes sont pris en charge ?', a: '<p>Windows 10 et 11, Windows Server ; Debian, Ubuntu, Rocky Linux, AlmaLinux et Fedora ; les deux dernières versions de macOS ; Android 10 ou plus récent en assistance accompagnée. iOS et iPadOS ne sont pas pris en charge. <a href="/fonctionnalites/agent/">L’agent</a>.</p>' },
          { q: 'Le bureau à distance fonctionne-t-il sous Linux ?', a: '<p>Oui, en session X11, ou sous Wayland avec GNOME ou KDE Plasma. <a href="/fonctionnalites/bureau-a-distance/">Bureau à distance</a>.</p>' }
        ]
      },
      {
        titre: 'La sécurité et la traçabilité',
        questions: [
          { q: 'L’utilisateur est-il prévenu d’une prise en main ?', a: '<p>Selon le réglage du groupe d’appareils : il doit accepter, il est seulement prévenu, ou rien (réservé aux serveurs et postes sans utilisateur). Sur Android, il accepte toujours. <a href="/fonctionnalites/bureau-a-distance/">Bureau à distance</a>.</p>' },
          { q: 'Les actions sont-elles tracées ?', a: '<p>Oui. Chaque action, réussie ou refusée, est inscrite dans le journal d’audit de l’organisation, en ajout seul, et les sessions terminal sont enregistrées par défaut. <a href="/fonctionnalites/journal-d-audit/">Journal d’audit</a>.</p>' },
          { q: 'Le trafic est-il chiffré ?', a: '<p>Oui : TLS 1.3 entre l’agent et le serveur, avec un certificat épinglé à l’installation, et une identité de l’agent vérifiée par signature Ed25519. Le relais du bureau et du terminal ne chiffre pas de bout en bout entre le navigateur et l’agent. <a href="/securite/">Sécurité</a>.</p>' },
          { q: 'La console a-t-elle une double authentification ?', a: '<p>Oui : application d’authentification (TOTP) et codes de secours. Les clés d’accès (passkeys) ne sont pas encore proposées.</p>' },
          { q: 'Peut-on limiter l’accès à la console par adresse IP ?', a: '<p>Oui, par une liste d’IP propre à chaque organisation (IPv4, IPv6, plages CIDR). <a href="/msp/">Prestataires et MSP</a>.</p>' },
          { q: 'Peut-on brancher un assistant IA ?', a: '<p>Oui, par un serveur MCP désactivé par défaut. L’assistant lit le parc et peut proposer un script ; rien ne s’exécute sans la validation d’un humain dans la console. <a href="/fonctionnalites/agents-ia/">Agents IA</a>.</p>' }
        ]
      }
    ],
    body: []
  },

  plan: {
    path: '/plan-du-site/',
    crumb: 'Plan du site',
    title: 'Plan du site · PALMI',
    description: 'Toutes les pages du site de PALMI : fonctionnalités, prestataires et MSP, sécurité, code ouvert, hébergement, questions fréquentes, pages juridiques.',
    kick: 'Plan du site',
    h1: 'Plan du site.',
    lede: 'Toutes les pages du site de PALMI, console libre d’administration et de prise en main à distance du parc.',
    resume: 'Toutes les pages du site.',
    final: false,
    body: []
  },

  introuvable: {
    path: '/',
    crumb: 'Page introuvable',
    title: 'Page introuvable · PALMI',
    description: 'Cette page n’existe pas ou a changé d’adresse.',
    kick: 'Erreur 404',
    h1: 'Page introuvable',
    lede: 'L’adresse n’existe pas ou a changé. Ces trois pages mènent à tout le site.',
    resume: '',
    body: []
  }
}
