// Comparatifs « PALMI et X » avec Medulla, NetLock RMM et Breeze (#387), français. Textes repris des brouillons
// du 24/12/2026 (avis juridique appliqué) : ne pas reformuler ici. Aucun tarif PALMI Cloud, aucun classement de
// prix, aucun « Choisir X si… », aucun logo de concurrent. Balisage : Markdown léger (**gras**), liens
// `[libellé](adresse)` et `@clé` pour une page du site. Preuves : docs/preuves/comparatifs/2026-12-24/.

const M = 'https://medulla-tech.io'
const D = 'https://docs.medulla-tech.io/books/medulla-guide-dutilisation-pas-a-pas/page'
const N = 'https://netlockrmm.com'
const NG = 'https://github.com/0x101-Cyber-Security/NetLock-RMM'
const B = 'https://docs.breezermm.com'
const BG = 'https://github.com/LanternOps/breeze'

const NON_VERIFIE = '« Non vérifié » signifie que les sources consultées ne permettent pas de conclure à la présence ou à l\'absence de cette fonction.'
const mention = (nom) => `Comparatif réalisé par Pulse myIT, éditeur de PALMI, en bêta. Sources consultées le 24/12/2026. Nous n'avons pas testé ${nom}. Sa mention n'implique aucun partenariat.`
const COUT = { q: 'Combien coûte l\'offre hébergée ?', a: 'PALMI Cloud n\'est pas encore commercialisé. Nous ne comparons donc pas les coûts hébergés.' }

export const LIBRES_FR = [
  {
    key: 'palmi-vs-medulla',
    nom: 'Medulla',
    title: 'PALMI et Medulla : fonctions, licences et hébergement',
    description: 'Supervision, sauvegarde, multi-clients, licences AGPL-3.0 et GPLv3 : ce que documentent PALMI et Medulla, avec sources datées et limites des deux.',
    mention: mention('Medulla'),
    enBref: 'PALMI et Medulla sont deux logiciels libres de gestion de parc, édités en France et installables sur votre serveur. **Medulla propose la supervision et les alertes**, ainsi que le suivi des vulnérabilités. Dans l\'offre mutualisée, la sauvegarde est exclue et les images système sont annoncées à venir. Son offre hébergée en France est déjà ouverte. PALMI est en bêta et ne propose ni supervision, ni alertes, ni sauvegarde. Il s\'adresse à ceux qui veulent un terminal interactif et un bureau à distance dans le navigateur, des journaux Windows lus depuis la console et un assistant IA dont chaque script est validé par un humain.',
    grille: [
      ['Inventaire du parc', 'Oui', 'Oui', `[Inventaire](${M}/solution-rmm/inventaire/) : « recense automatiquement le matériel, les logiciels installés avec leur version et la configuration réseau »`],
      ['Supervision et alertes', '**Non**', 'Oui', `[Supervision](${M}/solution-rmm/supervision-informatique/) : « 24 sondes prêtes à l'emploi » ; « Les alertes partent par courriel »`],
      ['Bureau à distance', 'Oui', 'Oui (VNC, RDP)', `[Documentation](${D}/prise-en-main-a-distance) : « CMD VNC RDP »`],
      ['Accord de l\'utilisateur', 'Oui, réglable par groupe', 'Oui en VNC, par défaut', 'Même page : « par défaut une demande d\'autorisation est envoyé a l\'utilisateur »'],
      ['Terminal à distance', 'Oui (PowerShell, cmd, sh, Bash)', 'Oui (CMD sous Windows)', `Même page. La [console XMPP](${D}/console-xmpp) sert à des « commandes non interactives »`],
      ['Scripts', 'Oui', 'Oui', `[Actions rapides](${D}/action-rapide-personnalisee) : « des scripts ou des commandes spécifiques »`],
      ['Déploiement de logiciels', 'Oui', 'Oui', `[Déploiement](${M}/solution-rmm/deploiement-logiciel/) : « distribuer, installer ou désinstaller des applications »`],
      ['Fenêtres de maintenance', 'Oui', 'Oui', 'Même page : « des fenêtres de maintenance ou des déclencheurs d\'événement »'],
      ['Correctifs Windows', 'Oui', 'Oui', `[Mises à jour](${M}/solution-rmm/gestion-mises-a-jour/) : « détecte les KB applicables par poste »`],
      ['Mises à jour Linux', 'Partiel (par paquets ou scripts, [page correctifs](@correctifs-windows))', 'Mentionnées, portée non précisée', '[Notes de version 5.6.6](https://github.com/medulla-tech/medulla/releases/tag/5.6.6) : « Review updates module for Linux updates »'],
      ['Vulnérabilités (CVE)', 'Non', 'Oui', `[Offre SaaS](${M}/saas/) : « scoring CVSS, priorisation »`],
      ['Sauvegarde des postes', '**Non**', 'Oui, sauf SaaS mutualisé', `[Offre SaaS](${M}/saas/) : mutualisé « Non disponible », dédié « Inclus (limite de 100 Go) »`],
      ['Images système', 'Non', 'Oui, « À venir » en SaaS mutualisé', `[Offre SaaS](${M}/saas/)`],
      ['Android', 'Oui (agent)', 'Oui (MDM)', `[MDM](${M}/solution-rmm/module-mdm/) : enrôlement, mode kiosque, prise en main de l'écran`],
      ['Séparation par client', 'Oui (organisations)', 'Oui (entités)', `[Page MSP](${M}/industrie/services-it-esn-msp/) : « multi-entités avec cloisonnement logique »`],
      ['Journal d\'audit', 'Oui', 'Oui ; historique global « À venir » en mutualisé', `[Audits](${M}/solution-rmm/audits-et-reporting/) : « Chaque opération réalisée sur une machine est journalisée »`],
      ['Journaux Windows dans la console', 'Oui', 'Non vérifié', 'Rien trouvé'],
      ['Assistant IA (MCP)', 'Oui, un humain valide', 'Non vérifié', 'Rien trouvé sur les pages lues']
    ],
    conditions: [
      ['Licence', 'AGPL-3.0, agent compris', 'Natsu indique dans ses CGV (22/09/2026) que Medulla est distribué sous GPLv3'],
      ['Chez vous', 'Gratuit, sans limite d\'appareils, Docker Compose', `« Open source et sans abonnement » ([script d'installation](${M}/script-medulla/)), script pour Debian 12 ; installation et support en complément`],
      ['Hébergé en France', 'Prévu, pas encore ouvert', '**Ouvert**, essai gratuit de 30 jours'],
      ['Tarifs hébergés', 'PALMI Cloud n\'est pas encore commercialisé', 'Par mois HT, 29 € pour 10 nœuds en mutualisé ou 169 € pour 100 en dédié, puis 1 € par nœud supplémentaire. L\'équivalence entre nœud et appareil n\'est pas établie'],
      ['Maturité', 'Bêta, v1.0 prévue', 'Version 5.6.6 ; « plus de 100 000 postes » selon l\'éditeur']
    ],
    sourcesConditions: [
      ['CGV (PDF)', `${M}/CGV.pdf`], ['offre SaaS', `${M}/saas/`], ['script d\'installation', `${M}/script-medulla/`], ['notes de version 5.6.6', 'https://github.com/medulla-tech/medulla/releases/tag/5.6.6'], ['audits et reporting', `${M}/solution-rmm/audits-et-reporting/`]
    ],
    choix: [
      { titre: 'Fonctions documentées de Medulla selon vos besoins', items: ['Vous voulez la supervision et les alertes dans le même outil, ou la sauvegarde avec l\'offre dédiée.', 'Vous préparez des postes à partir d\'images système.', 'Vous voulez dès maintenant un service hébergé en France.', 'Vous utilisez déjà GLPI : Medulla y stocke son inventaire.'] },
      { titre: 'Fonctions documentées de PALMI selon vos besoins', items: ['Vous voulez un terminal interactif sur Windows, Linux et macOS depuis le navigateur.', 'Vous voulez brancher votre propre assistant IA, avec validation humaine de chaque script.', 'Vous lisez souvent les journaux d\'événements Windows à distance.', 'Vous privilégiez la licence AGPL-3.0.'] }
    ],
    faq: [
      { q: 'PALMI remplace-t-il Medulla ?', a: 'Pas si vous utilisez la supervision, la sauvegarde ou les images système : PALMI n\'en propose aucune.' },
      COUT,
      { q: 'Peut-on essayer les deux ?', a: 'Oui, sur un poste de test. N\'installez pas les deux agents sur un parc en production sans essai préalable.' }
    ]
  },
  {
    key: 'palmi-vs-netlock-rmm',
    nom: 'NetLock RMM',
    title: 'PALMI et NetLock RMM : fonctions, licences et hébergement',
    description: 'Supervision, correctifs, prise en main, code publié, hébergement : ce que documentent PALMI et NetLock RMM, avec sources datées et limites des deux.',
    mention: mention('NetLock RMM'),
    enBref: 'NetLock RMM est édité en Allemagne, PALMI en France. Les deux s\'installent sur votre serveur. **NetLock propose la supervision avec alertes, les correctifs Linux et macOS et les tickets.** Son service hébergé est ouvert. PALMI est en bêta, sans supervision, ni alertes, ni tickets. Son serveur, sa console et son agent sont publiés sous AGPL-3.0. NetLock indique que son cœur reste sous AGPL et que le code de certaines fonctions n\'est pas publié. Chez vous, PALMI est gratuit sans limite d\'appareils.',
    grille: [
      ['Inventaire du parc', 'Oui', 'Oui', `[Dépôt](${NG}) : « Software & hardware inventory »`],
      ['Supervision et alertes', '**Non**', 'Oui', `[Supervision](${N}/features/monitoring) : « 350+ Sensors »`],
      ['Bureau à distance', 'Oui (Windows, Linux, macOS ; Android accompagné)', 'Oui (Windows, Linux, macOS, Android)', `[Dépôt](${NG}) : « remote control for Windows & Linux » ; [Notes de version](${N}/changelog) 3.3.0.11 (09/11/2026) : « Remote Screen Control for macOS and Android is now officially released » ; la [page Mobiles](${N}/features/mdm) indique encore pour Android : « Viewing only, with no remote control of the device »`],
      ['Accord de l\'utilisateur', 'Oui, réglable par groupe', 'Oui, en mode accompagné', `[Accès à distance](${N}/features/remote-access) : « either deny or allow »`],
      ['Terminal à distance', 'Oui (PowerShell, cmd, sh, Bash)', 'Oui', `[Notes de version](${N}/changelog), 3.0.0.0 : « Real-Time Remote Shell »`],
      ['Transfert de fichiers', 'Oui (Windows, Linux, macOS)', 'Oui', 'Accès à distance : « Download files Upload files »'],
      ['Scripts et tâches planifiées', 'Oui', 'Oui', `[Automatisation](${N}/features/automation) : « Schedule and run scripts with PowerShell, Bash, Zsh, and Python »`],
      ['Déploiement de logiciels', 'Oui', 'Oui', `[Déploiement](${N}/features/software-deployment) : « install, uninstall, or update »`],
      ['Fenêtres de maintenance', 'Oui', 'Oui', 'Dépôt : « smart maintenance windows »'],
      ['Correctifs Windows', 'Oui', 'Oui', `[Correctifs](${N}/features/patch-management) : « managed in the same approval queue »`],
      ['Mises à jour Linux', 'Partiel (par paquets ou scripts)', 'Oui', 'Dépôt : « Patch Windows, Linux, macOS & Docker »'],
      ['Vulnérabilités (CVE)', 'Non', 'Non, annoncé', 'Correctifs : « Coming soon CVE cross-reference, on the roadmap »'],
      ['Sauvegarde des postes', '**Non**', 'Non vérifié', 'Rien trouvé'],
      ['Images système', 'Non', 'Non vérifié', 'Rien trouvé'],
      ['Tickets', 'Non', 'Oui', `[Tickets](${N}/features/ticketing) : « A ticket moves through five statuses »`],
      ['Android', 'Oui (agent, prise en main accompagnée)', 'Oui (gestion et prise en main)', `[Mobiles](${N}/features/mdm) : enrôlement par QR code ; prise en main, voir la ligne « Bureau à distance »`],
      ['Séparation par client', 'Oui (organisations)', 'Oui', `[Multi-clients](${N}/features/multi-tenancy) : « Keep client systems separate and secure »`],
      ['Journal d\'audit', 'Oui', 'Oui', `[Audit](${N}/features/auditing) : « append-only record of everything operators do in the console »`],
      ['Journaux Windows dans la console', 'Oui', 'Oui', 'Dépôt : « Windows Event Log viewer »'],
      ['Assistant IA dans la console', 'Non', 'Oui', 'Notes de version 3.0.0.0 : « A pluggable LLM connector now sits inside the web console »'],
      ['Brancher son propre assistant (MCP)', 'Oui, un humain valide', 'Non vérifié. La version 3.0.0.0 (05/05/2026) décrit un assistant intégré sans prise en charge du protocole MCP ; situation actuelle non vérifiée', 'Même note : « There is no separate Model Context Protocol server process »']
    ],
    conditions: [
      ['Licence', 'AGPL-3.0, agent compris', 'NetLock indique que le cœur reste sous AGPL, que le code de certaines fonctions n\'est pas publié et que d\'autres parties sont accessibles sur demande'],
      ['Chez vous', 'Gratuit, sans limite d\'appareils', 'Gratuit jusqu\'à 25 appareils ; ensuite 55 € par mois, appareils illimités'],
      ['Hébergé par l\'éditeur', 'Prévu en France, pas encore ouvert', '**Ouvert** : Allemagne, Amérique du Nord, Australie ; essai de 14 jours'],
      ['Tarifs hébergés', 'PALMI Cloud n\'est pas encore commercialisé', 'Cloud dès 55 €/mois ; offre Professional pour 1 000 appareils ; offre Enterprise de 1 001 à 25 000 appareils, 55 € plus 0,06 € par appareil au-delà de 1 000, par mois'],
      ['Taxes', 'Sans objet avant l\'ouverture', 'Prix TTC affichés, même montant sans TVA facturée aux entreprises des autres pays de l\'UE ayant un numéro de TVA valide'],
      ['Maturité', 'Bêta, v1.0 prévue', 'Version 3.3.0.12 (novembre 2026)']
    ],
    sourcesConditions: [
      ['tarifs', `${N}/pricing/`], ['dépôt (licence)', NG], ['notes de version', `${N}/changelog`]
    ],
    choix: [
      { titre: 'Fonctions documentées de NetLock RMM selon vos besoins', items: ['Vous voulez la supervision, les alertes ou les tickets dans le même outil.', 'Vous gérez aussi les mises à jour de postes Linux et macOS.', 'Vous voulez une console en français ou dans l\'une des huit autres langues proposées.', 'Vous voulez dès maintenant un service hébergé.'] },
      { titre: 'Fonctions documentées de PALMI selon vos besoins', items: ['Vous voulez lire, vérifier et modifier le code du serveur, de la console et de l\'agent que vous utilisez.', 'Vous l\'installez chez vous pour plus de 25 appareils sans payer d\'abonnement.', 'Vous voulez brancher votre propre assistant IA, avec validation humaine de chaque script.'] }
    ],
    faq: [
      { q: 'NetLock RMM est-il libre ?', a: 'NetLock indique que le cœur reste sous AGPL, que le code de certaines fonctions n\'est pas publié et que d\'autres parties sont accessibles sur demande.' },
      COUT,
      { q: 'PALMI remplace-t-il NetLock RMM ?', a: 'Pas si vous utilisez la supervision ou les tickets : PALMI n\'en propose pas.' }
    ]
  },
  {
    key: 'palmi-vs-breeze',
    nom: 'Breeze',
    title: 'PALMI et Breeze RMM : fonctions, licences et hébergement',
    description: 'Supervision, sauvegarde, tickets, assistant IA, hébergement : ce que documentent PALMI et Breeze, avec sources datées et limites des deux.',
    mention: mention('Breeze'),
    enBref: 'PALMI et le cœur communautaire de Breeze sont sous AGPL-3.0 et gratuits en auto-hébergement ; les deux acceptent un assistant IA externe par MCP. **Breeze propose la supervision et les alertes, la sauvegarde, le suivi des vulnérabilités, les correctifs Linux, les tickets et la facturation.** PALMI ne propose ni supervision, ni sauvegarde, ni tickets. Il est édité en France, prévoit un hébergement en France et propose un agent Android. La console de Breeze existe aussi en français, dans une traduction automatique en attente de relecture selon sa documentation. Le service hébergé de Breeze, édité aux États-Unis, est ouvert en bêta publique, avec une région dans l\'UE.',
    grille: [
      ['Inventaire du parc', 'Oui', 'Oui', `[Logiciels](${B}/features/software-inventory/)`],
      ['Supervision et alertes', '**Non**', 'Oui', `[Moniteurs](${B}/features/monitors/) : « CPU above 90% for 15 minutes »`],
      ['Bureau à distance', 'Oui, dans le navigateur', 'Oui, avec l\'application Breeze Viewer', `[Accès à distance](${B}/features/remote-access/) : « Remote desktop sessions use WebRTC »`],
      ['Accord de l\'utilisateur', 'Oui, réglable par groupe', 'Oui, réglable', 'Même page : « Off / Notify / Consent »'],
      ['Terminal à distance', 'Oui (PowerShell, cmd, sh, Bash)', 'Oui', 'Même page : « It is a PTY session on the device »'],
      ['Transfert de fichiers', 'Oui (Windows, Linux, macOS)', 'Oui', 'Même page : « handled by the device Files tab »'],
      ['Scripts et tâches planifiées', 'Oui', 'Oui', `[Scripts](${B}/features/scripts/) : « on a schedule via Automations »`],
      ['Déploiement de logiciels', 'Oui', 'Oui', 'Logiciels : « MSI, EXE, DMG, DEB, PKG »'],
      ['Fenêtres de maintenance', 'Oui', 'Oui, logique différente', `[Maintenance](${B}/features/maintenance-windows/) : alertes, correctifs et scripts sont « selectively suppressed » pendant la plage`],
      ['Correctifs Windows', 'Oui', 'Oui', `[Correctifs](${B}/features/patch-management/)`],
      ['Mises à jour Linux', 'Partiel (par paquets ou scripts)', 'Oui', 'Même page : « apt (Debian, Ubuntu) or dnf/yum »'],
      ['Vulnérabilités (CVE)', 'Non', 'Oui', `[Vulnérabilités](${B}/features/vulnerability-management/) : « finds the known security flaws (CVEs) »`],
      ['Sauvegarde des postes', '**Non**', 'Oui', `[Sauvegarde](${B}/backup/overview/) : « Back up selected directories »`],
      ['Images système', 'Non', 'Oui ; restauration complète en bêta', 'Même page : « Full system state capture » ; « Bare Metal Recovery Beta »'],
      ['Tickets', 'Non', 'Oui', `[Dépôt](${BG}) : « one ticket queue »`],
      ['Android', 'Oui (agent)', 'Non vérifié', `Rien trouvé sur un agent pour appareils Android ; l'[application mobile](${B}/features/mobile/) sert aux techniciens`],
      ['Séparation par client', 'Oui (organisations)', 'Oui', `[Partenaires](${B}/reference/partner-management/) : partenaire, organisation, site`],
      ['Journal d\'audit', 'Oui', 'Oui', `[Journaux](${B}/reference/audit-logs/) : « record every significant action »`],
      ['Journaux Windows dans la console', 'Oui', 'Oui', 'Même page : « Collect OS-level event logs from managed devices »'],
      ['Assistant IA dans la console', 'Non', 'Oui', `[IA](${B}/features/ai/)`],
      ['Brancher son propre assistant (MCP)', 'Oui, un humain valide', 'Oui. Les actions de niveau 3 sont bloquées par défaut. Une option permet de demander une validation humaine, avec des exceptions configurables pour certains comptes', `[MCP](${B}/features/mcp-server/) : « 100+ callable operations » ; « By default a Tier 3 tools/call is refused »`]
    ],
    conditions: [
      ['Licence', 'AGPL-3.0, agent compris', `Le code hors dossier \`ee/\` relève de l'AGPL-3.0. Le dossier \`ee/\` relève de la [licence commerciale Breeze](${BG}/blob/main/ee/LICENSE)`],
      ['Chez vous', 'Gratuit, sans limite d\'appareils', '« $0 forever », appareils et techniciens illimités ; support en option. Seul le cœur communautaire est présenté ici comme gratuit en auto-hébergement'],
      ['Hébergé par l\'éditeur', 'Prévu en France, pas encore ouvert', '**Ouvert en bêta publique**, régions États-Unis et UE'],
      ['Tarifs hébergés', 'PALMI Cloud n\'est pas encore commercialisé', 'Breeze Cloud, en bêta publique, facture en USD HT par mois : 199 USD sous 50 appareils, puis 4 USD par appareil, 3 dès 1 000 et 2,50 dès 2 500 pour tout le parc'],
      ['Compris dans l\'offre hébergée', 'À préciser à l\'ouverture', 'Tickets, facturation et support ; stockage des sauvegardes et consommation IA en supplément'],
      ['Maturité', 'Bêta, v1.0 prévue', 'Version 0.133.0 (décembre 2026)']
    ],
    sourcesConditions: [
      ['tarifs', 'https://breezermm.com/pricing/'], ['dépôt', BG], ['versions publiées', `${BG}/releases`], ['réglages régionaux', `${B}/reference/regional-settings/`]
    ],
    choix: [
      { titre: 'Fonctions documentées de Breeze selon vos besoins', items: ['Vous voulez supervision, sauvegarde, tickets et facturation dans un seul outil.', 'Vous suivez les vulnérabilités de vos postes.', 'Vous voulez un assistant IA déjà intégré à la console.'] },
      { titre: 'Fonctions documentées de PALMI selon vos besoins', items: ['Vous voulez un éditeur français et, à terme, un hébergement en France.', 'Vous gérez aussi des appareils Android.', 'Vous voulez prendre la main depuis le navigateur, sans application à installer côté technicien.', 'Vous cherchez l\'inventaire, la prise en main, les scripts et les correctifs Windows.'] }
    ],
    faq: [
      { q: 'Les deux sont-ils libres ?', a: 'PALMI est sous AGPL-3.0. Chez Breeze, le code hors dossier `ee/` relève de l\'AGPL-3.0 et le dossier `ee/` d\'une licence commerciale.' },
      COUT,
      { q: 'PALMI remplace-t-il Breeze ?', a: 'Pas si vous utilisez la supervision, la sauvegarde ou les tickets : PALMI n\'en propose pas.' }
    ]
  }
]

export const COMMUN_FR = {
  nonVerifie: NON_VERIFIE,
  critere: 'Critère',
  fonction: 'Fonction',
  conditions: 'Conditions',
  sourceDe: (nom) => `Source ${nom} (passage)`,
  sourcesConditions: 'Sources des conditions, consultées le 24/12/2026 :',
  faqTitre: 'Questions fréquentes',
  sourcesPalmi: {
    titre: 'Sources de la colonne PALMI',
    intro: 'Pages du site PALMI copiées le 24/12/2026. Elles disent ce que PALMI documente ; ce ne sont pas des essais.',
    head: ['Fonction', 'Page PALMI', 'Passage'],
    rows: [
      ['Inventaire du parc', '[inventaire](@inventaire)', '« système, matériel, disques, réseau et logiciels installés, remontés par l\'agent »'],
      ['Supervision et alertes', '[open source](@open-source)', '« Pas de supervision ni d\'alertes »'],
      ['Bureau à distance', '[bureau à distance](@bureau-a-distance)', '« un appareil Windows, Linux, macOS ou Android depuis le navigateur »'],
      ['Accord de l\'utilisateur', '[bureau à distance](@bureau-a-distance)', '« Le consentement de l\'utilisateur se règle par groupe d\'appareils »'],
      ['Terminal à distance', '[terminal](@terminal-a-distance)', '« un terminal PowerShell, cmd, sh ou Bash sur un appareil Windows, Linux ou macOS »'],
      ['Transfert de fichiers', '[transfert](@transfert-de-fichiers)', '« parcourt ses dossiers, envoie et récupère des fichiers »'],
      ['Scripts', '[scripts](@scripts)', '« lance un script PowerShell, cmd, sh ou Bash sur un appareil, une sélection ou un groupe »'],
      ['Tâches planifiées', '[tâches](@taches-planifiees)', '« selon une récurrence cron »'],
      ['Déploiement de logiciels', '[déploiement](@deploiement-logiciels)', '« Les paquets MSI, EXE silencieux, winget, .deb et .rpm sont pris en charge »'],
      ['Fenêtres de maintenance', '[fenêtres](@fenetres-de-maintenance)', '« une plage horaire récurrente »'],
      ['Correctifs Windows', '[correctifs](@correctifs-windows)', '« liste les correctifs Windows en attente sur chaque poste »'],
      ['Mises à jour Linux', '[déploiement](@deploiement-logiciels) et [scripts](@scripts)', 'Pas de liste de mises à jour Linux ; paquets .deb et .rpm, ou scripts'],
      ['Vulnérabilités (CVE), images système', 'aucune page', 'Recherche dans le code du dépôt le 24/12, sans résultat'],
      ['Sauvegarde des postes, tickets', '[open source](@open-source)', '« Ni ticketing ni CMDB non plus, ni sauvegarde ou antivirus managés »'],
      ['Android', '[bureau à distance](@bureau-a-distance)', 'Voir « Bureau à distance »'],
      ['Séparation par client', '[MSP](@msp)', '« une organisation par client, cloisonnée »'],
      ['Journal d\'audit', '[audit](@journal-d-audit)', '« le journal est en ajout seul »'],
      ['Journaux Windows', '[journaux](@journaux-windows)', '« lit les journaux d\'événements Windows d\'un poste depuis la console »'],
      ['Assistant IA dans la console', '[agents IA](@agents-ia)', 'PALMI expose un serveur MCP ; l\'assistant est celui du client'],
      ['Brancher son assistant (MCP)', '[agents IA](@agents-ia)', '« rien ne s\'exécute sans la validation d\'un humain dans la console »'],
      ['Gratuit chez soi', '[tarifs](@tarifs)', '« gratuit, illimité, toutes les fonctions incluses »'],
      ['Offre hébergée', '[tarifs](@tarifs)', '« n\'est pas encore ouvert »'],
      ['Licence', '[dépôt](https://github.com/pulsemyit/Palmi)', '« GNU AFFERO GENERAL PUBLIC LICENSE »']
    ]
  }
}
