// Question-réponse d'ouverture des comparatifs (GEO, issue #267) : une question par besoin, posée comme un lecteur
// la poserait à un moteur de réponse, et une réponse courte qui dit aussi les limites de PALMI. Chaque affirmation
// de la réponse s'appuie sur un extrait recopié mot pour mot d'une capture du site PALMI (dossier
// docs/preuves/comparatifs/2026-12-18/) ; tests/comparatifs.test.mjs vérifie chaque extrait dans son fichier, et
// vs-grille-preuves.mjs en écrit les lignes de preuve. Le titre de la page (balise <title>) suit le même besoin.

const SRC = {
  msp: 'palmi/p14-palmi-project-org-msp.txt',
  agent: 'palmi/p13-palmi-project-org-fonctionnalites-agent.txt',
  taches: 'palmi/p05-palmi-project-org-fonctionnalites-taches-planifiees.txt',
  scripts: 'palmi/p04-palmi-project-org-fonctionnalites-scripts.txt',
  deploiement: 'palmi/p06-palmi-project-org-fonctionnalites-deploiement-logiciels.txt',
  correctifs: 'palmi/p07-palmi-project-org-fonctionnalites-correctifs-windows.txt',
  inventaire: 'palmi/p09-palmi-project-org-fonctionnalites-inventaire.txt',
  audit: 'palmi/p11-palmi-project-org-fonctionnalites-journal-d-audit.txt',
  bureau: 'palmi/p03-palmi-project-org-fonctionnalites-bureau-a-distance.txt',
  libre: 'palmi/p16-palmi-project-org-open-source.txt',
  heberg: 'palmi/p17-palmi-project-org-hebergement.txt',
  faq: 'palmi/p20-palmi-project-org-faq.txt'
}
const SRC_EN = {
  msp: 'palmi-en/e14-palmi-project-org-en-msp.txt',
  agent: 'palmi-en/e13-palmi-project-org-en-features-agent.txt',
  taches: 'palmi-en/e05-palmi-project-org-en-features-scheduled-tasks.txt',
  scripts: 'palmi-en/e04-palmi-project-org-en-features-scripts.txt',
  deploiement: 'palmi-en/e06-palmi-project-org-en-features-software-deployment.txt',
  correctifs: 'palmi-en/e07-palmi-project-org-en-features-windows-updates.txt',
  inventaire: 'palmi-en/e09-palmi-project-org-en-features-inventory.txt',
  audit: 'palmi-en/e11-palmi-project-org-en-features-audit-log.txt',
  bureau: 'palmi-en/e03-palmi-project-org-en-features-remote-desktop.txt',
  libre: 'palmi-en/e16-palmi-project-org-en-open-source.txt',
  heberg: 'palmi-en/e17-palmi-project-org-en-hosting.txt'
}

// Extraits communs (mot pour mot, espaces regroupés).
const P = {
  libre: { f: SRC.libre, x: 'PALMI est un logiciel libre publié sous licence GNU AGPL-3.0, agent compris.' },
  serveur: { f: SRC.heberg, x: 'PALMI s’installe dès maintenant sur votre propre serveur Linux avec Docker Compose, sans compte tiers.' },
  agent: { f: SRC.faq, x: 'Un agent installé sur chaque appareil la relie au serveur.' },
  supervision: { f: SRC.libre, x: 'Pas de supervision ni d’alertes' },
  ios: { f: SRC.agent, x: 'iOS et iPadOS ne sont pas pris en charge.' },
  cloison: { f: SRC.msp, x: 'Une organisation cloisonnée par client, rôles et audit par organisation.' },
  inventaire: { f: SRC.inventaire, x: 'PALMI tient l’inventaire de chaque appareil enrôlé : système, matériel, disques, réseau et logiciels installés, remontés par l’agent.' },
  planif: { f: SRC.taches, x: 'Scripts relancés selon une récurrence cron, rattrapage des appareils hors ligne.' },
  bibli: { f: SRC.scripts, x: 'Les scripts sont rangés dans une bibliothèque propre à chaque organisation.' },
  deploie: { f: SRC.deploiement, x: 'MSI, EXE, winget, .deb et .rpm, suivis appareil par appareil.' },
  correctifsFen: { f: SRC.correctifs, x: 'Installation immédiate ou programmée, dans une fenêtre de maintenance si besoin.' },
  windowsSeul: { f: SRC.correctifs, x: 'Sur quels systèmes ? Windows seulement.' },
  audit: { f: SRC.audit, x: 'PALMI inscrit chaque action dans un journal d’audit propre à l’organisation : son auteur, sa cible, son résultat et sa date, réussites comme échecs.' },
  bureau: { f: SRC.bureau, x: 'Prendre la main sur l’écran depuis le navigateur, consentement par groupe.' },
  manques: { f: SRC.libre, x: 'Ni ticketing ni CMDB non plus, ni sauvegarde ou antivirus managés.' }
}
const PE = {
  libre: { f: SRC_EN.libre, x: 'PALMI is open-source software published under the GNU AGPL-3.0 license, agent included.' },
  serveur: { f: SRC_EN.heberg, x: 'PALMI installs right now on your own Linux server with Docker Compose, without any third-party account.' },
  agent: { f: SRC_EN.agent, x: 'The agent is a service installed on each device you manage' },
  supervision: { f: SRC_EN.libre, x: 'No monitoring or alerting' },
  ios: { f: SRC_EN.agent, x: 'iOS and iPadOS are not supported.' },
  cloison: { f: SRC_EN.msp, x: 'One isolated organization per customer, roles and audit per organization.' },
  inventaire: { f: SRC_EN.inventaire, x: 'PALMI keeps the inventory of each enrolled device: system, hardware, disks, network and installed software, reported by the agent.' },
  planif: { f: SRC_EN.taches, x: 'Scripts run on a cron schedule, catch-up for offline devices.' },
  bibli: { f: SRC_EN.scripts, x: 'Scripts are kept in a library that belongs to each organization.' },
  deploie: { f: SRC_EN.deploiement, x: 'MSI, EXE, winget, .deb and .rpm, tracked device by device.' },
  correctifsFen: { f: SRC_EN.correctifs, x: 'within a maintenance window if needed.' },
  windowsSeul: { f: SRC_EN.correctifs, x: 'On which systems? Windows only.' },
  audit: { f: SRC_EN.audit, x: 'PALMI writes each action to an audit log that belongs to the organization: its author, target, result and date, failures as well as successes.' },
  bureau: { f: SRC_EN.bureau, x: 'Take control of the screen from the browser, consent per group.' },
  manques: { f: SRC_EN.libre, x: 'No ticketing or CMDB either, and no' },
  manques2: { f: SRC_EN.libre, x: 'managed backup or antivirus.' }
}

/** Question-réponse et titre de page, par comparatif et par langue. `a` : réponse (Markdown léger du site). */
export const GEO = {
  'palmi-vs-meshcentral': {
    fr: {
      title: 'Alternative à MeshCentral pour gérer un parc | PALMI',
      q: 'PALMI est-il une alternative libre à MeshCentral pour gérer plusieurs clients ?',
      a: 'Oui, si vous voulez intervenir à distance et gérer le parc de chaque client séparément. PALMI est un logiciel libre (AGPL-3.0) qui s\'installe sur votre propre serveur, avec une organisation cloisonnée par client. Son agent, installé sur chaque appareil, en tient l\'inventaire, relance des scripts planifiés et déploie des logiciels. Limites : PALMI ne propose pas de supervision ni d\'alertes dans la version examinée, et ne convient pas si vous cherchez un accès sans agent.',
      preuves: [P.libre, P.serveur, P.cloison, P.agent, P.inventaire, P.planif, P.deploie, P.supervision]
    },
    en: {
      title: 'Self-hosted MeshCentral alternative for MSPs | PALMI',
      q: 'Is PALMI an open-source MeshCentral alternative for MSPs?',
      a: 'Yes, if you need remote access and a separate fleet for each customer. PALMI is open-source software (AGPL-3.0) that you install on your own server, with one isolated organization per customer. Its agent, installed on each device, keeps its inventory, runs scheduled scripts and deploys software. Limits: PALMI does not provide monitoring or alerts in the version reviewed, and it is not a fit if you need agentless access.',
      preuves: [PE.libre, PE.serveur, PE.cloison, PE.agent, PE.inventaire, PE.planif, PE.deploie, PE.supervision]
    }
  },
  'palmi-vs-rustdesk': {
    fr: {
      title: 'Alternative à RustDesk avec inventaire du parc | PALMI',
      q: 'PALMI est-il une alternative libre à RustDesk qui ajoute l\'inventaire à la prise en main ?',
      a: 'Oui, pour un parc géré. En plus de la prise en main de l\'écran depuis le navigateur, PALMI, logiciel libre (AGPL-3.0) installé sur votre propre serveur, tient l\'inventaire de chaque appareil, exécute des scripts, déploie des logiciels et inscrit chaque action dans un journal d\'audit. Limites : chaque appareil doit avoir l\'agent PALMI, iOS et iPadOS ne sont pas pris en charge, et PALMI ne propose pas de supervision ni d\'alertes dans la version examinée.',
      preuves: [P.bureau, P.libre, P.serveur, P.inventaire, P.bibli, P.deploie, P.audit, P.agent, P.ios, P.supervision]
    },
    en: {
      title: 'RustDesk alternative with device inventory | PALMI',
      q: 'Is PALMI an open-source RustDesk alternative that adds inventory to remote control?',
      a: 'Yes, for a managed fleet. On top of taking control of the screen from the browser, PALMI, open-source software (AGPL-3.0) installed on your own server, keeps the inventory of each device, runs scripts, deploys software and writes each action to an audit log. Limits: each device needs the PALMI agent, iOS and iPadOS are not supported, and PALMI does not provide monitoring or alerts in the version reviewed.',
      preuves: [PE.bureau, PE.libre, PE.serveur, PE.inventaire, PE.bibli, PE.deploie, PE.audit, PE.agent, PE.ios, PE.supervision]
    }
  },
  'palmi-vs-teamviewer': {
    fr: {
      title: 'Alternative auto-hébergée à TeamViewer pour l\'assistance | PALMI',
      q: 'PALMI est-il une alternative libre et auto-hébergée à TeamViewer pour assister un utilisateur ?',
      a: 'Oui, pour les appareils d\'un parc que vous gérez. PALMI, logiciel libre (AGPL-3.0) installé sur votre propre serveur, prend la main sur l\'écran depuis le navigateur, et le consentement de l\'utilisateur se règle par groupe d\'appareils. Limites : un agent doit être installé sur chaque appareil, ce qui exclut le dépannage ponctuel d\'un appareil sans agent ; iOS et iPadOS ne sont pas pris en charge, et PALMI ne propose pas de supervision ni d\'alertes dans la version examinée.',
      preuves: [P.libre, P.serveur, P.bureau, P.agent, P.ios, P.supervision]
    },
    en: {
      title: 'Self-hosted TeamViewer alternative for remote support | PALMI',
      q: 'Is PALMI an open-source, self-hosted TeamViewer alternative for supporting a user?',
      a: 'Yes, for the devices of a fleet you manage. PALMI, open-source software (AGPL-3.0) installed on your own server, takes control of the screen from the browser, and user consent is set per device group. Limits: an agent must be installed on each device, which rules out one-off support on a device without the agent; iOS and iPadOS are not supported, and PALMI does not provide monitoring or alerts in the version reviewed.',
      preuves: [PE.libre, PE.serveur, PE.bureau, PE.agent, PE.ios, PE.supervision]
    }
  },
  'palmi-vs-tactical-rmm': {
    fr: {
      title: 'Alternative à Tactical RMM pour les scripts par client | PALMI',
      q: 'PALMI est-il une alternative libre à Tactical RMM pour planifier des scripts par client ?',
      a: 'Oui, si votre besoin est l\'automatisation par client. PALMI, logiciel libre (AGPL-3.0) installé sur votre propre serveur, range les scripts dans une bibliothèque propre à chaque organisation, une organisation cloisonnée par client, et les relance selon une récurrence cron, avec rattrapage des appareils hors ligne. Limites : Tactical RMM fait de la supervision avec alertes, ce que PALMI ne propose pas dans la version examinée ; gardez alors un outil de supervision.',
      preuves: [P.libre, P.serveur, P.bibli, P.cloison, P.planif, { f: 'concurrents/c01-docs-tacticalrmm-com.txt', x: 'Automated checks with email/SMS/Webhooks alerting (cpu, disk, memory, services, scripts, event logs)' }, P.supervision]
    },
    en: {
      title: 'Tactical RMM alternative for per-customer scripts | PALMI',
      q: 'Is PALMI an open-source Tactical RMM alternative for scheduling scripts per customer?',
      a: 'Yes, if what you need is automation per customer. PALMI, open-source software (AGPL-3.0) installed on your own server, keeps scripts in a library that belongs to each organization, one isolated organization per customer, and runs them on a cron schedule, with catch-up for offline devices. Limits: Tactical RMM includes monitoring with alerts, which PALMI does not provide in the version reviewed; keep a monitoring tool in that case.',
      preuves: [PE.libre, PE.serveur, PE.bibli, PE.cloison, PE.planif, { f: 'concurrents/c01-docs-tacticalrmm-com.txt', x: 'Automated checks with email/SMS/Webhooks alerting (cpu, disk, memory, services, scripts, event logs)' }, PE.supervision]
    }
  },
  'palmi-vs-ninjaone': {
    fr: {
      title: 'Alternative libre à NinjaOne pour déploiements et correctifs | PALMI',
      q: 'PALMI est-il une alternative libre à NinjaOne pour déployer des logiciels et des correctifs Windows ?',
      a: 'Oui, sur ce périmètre. PALMI, logiciel libre (AGPL-3.0) installé sur votre propre serveur, déploie des paquets MSI, EXE, winget, .deb et .rpm, suivis appareil par appareil, et installe les correctifs Windows tout de suite ou dans une fenêtre de maintenance. Limites : PALMI ne gère les correctifs que sous Windows ; il ne propose pas de supervision ni d\'alertes dans la version examinée, ni sauvegarde managée ni ticketing, et ne prend pas en charge iOS et iPadOS.',
      preuves: [P.libre, P.serveur, P.deploie, P.correctifsFen, P.windowsSeul, P.supervision, P.manques, P.ios]
    },
    en: {
      title: 'Open-source NinjaOne alternative for deployment and patching | PALMI',
      q: 'Is PALMI an open-source NinjaOne alternative for software deployment and Windows patching?',
      a: 'Yes, within that scope. PALMI, open-source software (AGPL-3.0) installed on your own server, deploys MSI, EXE, winget, .deb and .rpm packages, tracked device by device, and installs Windows updates right away or within a maintenance window. Limits: PALMI only patches Windows; it does not provide monitoring or alerts in the version reviewed, nor managed backup or ticketing, and does not support iOS and iPadOS.',
      preuves: [PE.libre, PE.serveur, PE.deploie, PE.correctifsFen, PE.windowsSeul, PE.supervision, PE.manques, PE.manques2, PE.ios]
    }
  }
}

/**
 * Index : une entrée par besoin, chacune vers le comparatif qui y répond (pas de page quasi identique par besoin).
 * Le texte de chaque entrée reprend la question de la page visée.
 */
export const BESOINS = ['palmi-vs-rustdesk', 'palmi-vs-teamviewer', 'palmi-vs-tactical-rmm', 'palmi-vs-ninjaone', 'palmi-vs-meshcentral']

/** Liens « preuves » sous chaque réponse : pages du site qui établissent ses affirmations. */
export const LIENS_GEO = {
  fr: { titre: 'Les preuves sur le site :', pages: [['fonctionnalites', 'fonctionnalités'], ['msp', 'gestion par client'], ['open-source', 'licence'], ['doc-installation', 'installation']] },
  en: { titre: 'Proof on the site:', pages: [['fonctionnalites', 'features'], ['msp', 'per-customer management'], ['open-source', 'license'], ['doc-installation', 'installation']] }
}
