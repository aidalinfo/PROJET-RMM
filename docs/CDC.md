---
title: "Cahier des charges — plateforme libre d'administration et de prise en main à distance du parc"
subtitle: "Agent et serveur écrits en Rust, console Nuxt, modèle entièrement open source"
author: "Killian Stein — Aidalinfo / Pulse myIT, Marly (57)"
date: "26 novembre 2026"
lang: fr
---

| | |
|---|---|
| **Document** | Cahier des charges |
| **Version** | **0.3 — brouillon pour relecture** |
| **Date** | 26 novembre 2026 |
| **Auteur** | Killian Stein, Aidalinfo / Pulse myIT |
| **Destinataires** | Direction Aidalinfo, équipe technique, relecteurs externes |
| **Statut** | Non engageant. Aucune décision d'investissement n'est prise par ce document. |
| **Modifications** | Voir le **journal des modifications** en fin de document. |

> **Comment lire ce document.** Chaque affirmation technique porte sa source. Une référence de la forme `fichier.js:123` renvoie au dépôt **MeshCentral** cloné et analysé le 26/11/2026 (branche `master`, commit `bf9af13`, « improve Clipboard in modern ui », 26/11/2026 16:09 +0100) ; la méthode est en **annexe A**. Les chiffres de crates Rust viennent de l'API publique de crates.io et de docs.rs, lus le 26/11/2026. Tout ce qui n'a pas été vérifié de première main est écrit « à vérifier » ou « hypothèse », et repris en **section 15** (30 points). Les charges et délais sont des **ordres de grandeur non engageants**, donnés en fourchettes.

\newpage

# 1. Contexte et problème à résoudre

## 1.1 Qui commande

Aidalinfo / Pulse myIT est un prestataire d'infogérance (MSP) basé à Marly (57). Son activité quotidienne consiste à maintenir des parcs **très majoritairement Windows** chez des clients distincts les uns des autres. Elle édite par ailleurs une plateforme produit (Pulse Chat / Pulse myIT) et un Hub 360 (SSO OIDC), sur une pile maison : Nuxt 4, Nuxt UI 4, Better Auth, Prisma + PostgreSQL, Docker, Coolify en préproduction, Kubernetes en production, pnpm, Conventional Commits, i18n FR/EN.

## 1.2 Le problème, dans les mots du commanditaire

> « Il y a pas mal d'outils de prise en main à distance pratiques mais en même temps non. Comme RustDesk, ou c'est cool mais certaines fonctions restent à désirer, TeamViewer aussi. J'aimerais un logiciel open source qui permet l'accès/prise de main à distance, gestion/publication de paquets pour la maintenance du parc, prise en main PowerShell, accès aux logs d'event Windows, etc. C'est aussi un enjeu de sécu, je pense qu'on devrait avoir un code ouvert pour protéger au mieux les machines qui l'utilisent. »

Trois besoins se superposent, et ils n'appellent pas les mêmes réponses :

1. **Un besoin fonctionnel.** Les outils de prise en main pure règlent un problème sur quatre. Il manque la publication de paquets, l'exécution de scripts et la lecture des journaux Windows — c'est-à-dire tout ce qui permet d'agir sur un parc sans ouvrir une session interactive sur chaque poste.
2. **Un besoin de maîtrise.** Un agent d'administration à distance tourne en `SYSTEM` sur chaque poste client. C'est le composant le plus privilégié du parc. Que son code soit auditable n'est pas un confort idéologique : c'est la seule façon de répondre à un client qui demande ce que fait exactement le binaire qu'on lui installe.
3. **Un besoin commercial.** Un MSP qui veut intégrer un outil à sa propre offre doit pouvoir le faire sans demander la permission à un éditeur. C'est là que les produits existants achoppent (section 3).

## 1.3 Les quatre fonctions socle

1. **Prise en main à distance** — bureau distant, traversée NAT, sans port entrant chez le client.
2. **Déploiement de paquets et de correctifs** — publier un logiciel ou un correctif sur un ensemble de postes, et savoir ce qui a été installé où.
3. **Exécution PowerShell distante** — lancer une commande ou un script sur un poste ou un groupe, et en récupérer la sortie.
4. **Consultation des journaux d'événements Windows** — lire l'Observateur d'événements depuis la console, sans prise en main interactive.

## 1.4 Ce que ce document décide, et ce qu'il ne décide pas

Il fixe le périmètre, l'architecture, les exigences et la trajectoire. Il ne constitue ni un engagement de charge, ni un engagement de date, ni une décision de lancement. Le **jalon 0** (section 14) est précisément là pour produire les éléments qui manquent pour décider.

\newpage

# 2. Objectifs et non-objectifs

## 2.1 Objectifs

| # | Objectif | Vérifiable par |
|---|---|---|
| O1 | Couvrir les quatre fonctions socle (§1.3) sur un parc Windows | Recette fonctionnelle par lot, section 6 |
| O2 | Publier l'intégralité du code source, sans aucune fonction réservée | Dépôt public, aucun module propriétaire |
| O3 | Permettre à un tiers d'auto-héberger le produit **gratuitement et complètement** | Procédure d'installation exécutée par un relecteur externe |
| O4 | Écrire **en Rust** l'agent et les services serveur | Inventaire des langages du monorepo, section 4.7 |
| O5 | Offrir une console web utilisable au quotidien par un technicien | Recette d'usage : temps pour ouvrir une session, nombre de clics |
| O6 | Fonctionner sans aucun compte chez un tiers payant dans la configuration par défaut | Installation de bout en bout sans abonnement Azure ni Apple |
| O7 | Tenir la cible de **~100 agents** sans effort d'exploitation particulier | Jalon de charge, section 7.2 |
| O8 | Permettre à Aidalinfo de vendre l'hébergement du produit | Modèle économique, section 10 |
| O9 | Rendre l'installation **scriptable et reproductible**, sans interface graphique | Lot 7, section 6 |

## 2.2 Non-objectifs explicites

Cette section est la plus importante du document pour la maîtrise du projet. Toute demande qui y figure est, par défaut, refusée, et ne peut être rouverte que par une décision explicite et tracée.

| # | Non-objectif | Pourquoi |
|---|---|---|
| N1 | **Ne pas devenir un RMM complet.** Pas de ticketing, pas de CMDB généraliste, pas de supervision/alerting, pas de sauvegarde managée, pas d'antivirus managé. | C'est le risque n°1 du projet (section 13). Le ticketing existe déjà chez Aidalinfo (GLPI / Pulse myIT). |
| N2 | **Ne pas copier-coller le code de MeshCentral ni de RustDesk.** Ce sont des **implémentations de référence qu'on étudie**, pas des bases dont on dérive. | Consigne explicite du commanditaire. Voir §4.2 pour la discipline qui en découle. |
| N3 | **Pas de support Intel AMT / vPro.** | ~10 400 lignes y sont consacrées dans MeshCentral (§4.3) pour un besoin nul sur le parc cible. |
| N4 | **Pas d'architecture pour 10 000 agents.** Pas de sharding, pas de file de messages distribuée, pas de multi-région, pas de fédération inter-serveurs. | La cible est ~100 agents. On conçoit pour tenir 1 000 sans réécriture ; au-delà, c'est un autre projet. Une instance unique + PostgreSQL est le point de départ. |
| N5 | **Pas d'application de bureau pour le technicien.** La console est une application web. | Cohérence avec la pile maison. Voir §9.1 pour la levée d'ambiguïté sur « un build pour Windows/macOS/Linux ». |
| N6 | **Pas d'open-core, pas d'édition entreprise, pas de fonction payante.** | Décision du commanditaire, mise à jour par Killian le 19/12/2026 (canal Palmi) : « Logiciel libre auto-hébergé ; hébergement et prestations de support éventuels selon l'offre et la commande » (section 10). |
| N7 | **Pas de dépendance obligatoire à Pulse myIT.** Le produit doit fonctionner seul. | Un produit libre dont l'installation suppose le SSO d'un éditeur n'est pas réellement auto-hébergeable (section 12). |
| N8 | **Pas de support iOS côté agent.** *Rouvert pour Android le 01/12/2026 (ADR 0020, lot 13).* | iOS n'offre aucune API de contrôle à une application tierce (ADR 0020). Android : décision du commanditaire du 01/12/2026, assistance accompagnée. |
| N9 | **Pas de moteur de script embarqué dans l'agent en v1.** | MeshCentral embarque un interpréteur JavaScript dans son agent (§4.3, mécanisme 9). C'est puissant et c'est une surface d'attaque majeure sur un processus `SYSTEM`. Nos fonctions sont compilées. À réexaminer après la v1, pas avant. |
| N10 | **Pas de développement simultané des trois systèmes d'exploitation.** Windows d'abord, Linux ensuite, macOS en dernier. Les trois sont dans le périmètre v1 : c'est un **ordre de travail**, pas une exclusion. | Séquence argumentée en §9.4. |

\newpage

# 3. État de l'art, et ce qu'on en fait

## 3.1 Tableau comparatif

| | **Tactical RMM** | **MeshCentral** | **NetLock RMM** | **RustDesk** |
|:--------|:--------------|:----------------|:----------|:----------|
| Prise en main à distance | Oui | **Oui** (cœur du produit) | Oui | **Oui** (seule fonction) |
| Exécution PowerShell | Oui | **Oui** (protocoles 6 et 9, `meshrelay.js:42-57` ; `runcommands`, `meshuser.js:3242`) | Oui | Non |
| Journaux d'événements Windows | Oui, d'après son README | **Non** : aucune occurrence de `eventlog`, `Get-WinEvent` ou `wevtutil` dans `agents/meshcore.js` | Oui | Non |
| Paquets / correctifs Windows | Oui (Chocolatey, patch management) | **Non** : seulement la consultation (`winupdates`, `winupdatesinstalled`, `winupdateshistory`, `agents/meshcore.js:4979`) | Oui | Non |
| Licence | « Tactical RMM License v1.0 » — **« is not an open-source software license »** (texte de la licence). GitHub : `NOASSERTION`. Serveur **et** agent. | Apache-2.0 | **AGPL au départ, open-core depuis 2026**, commits publics suspendus | **AGPL-3.0** (client et serveur) |
| Dérivation / intégration produit | **Interdite sans accord écrit d'AmidaWare** : SaaS, revente, et même « the offering of installation and/or configuration services » | Autorisée, y compris fermée | Partielle ; signal de gouvernance négatif | Autorisée sous copyleft AGPL |
| Coût réel | Agents Windows **signés réservés aux sponsors** ; palier 1 à **55 $/mois ou 600 $/an** (<200 agents) ; chaque génération ou auto-update d'agent appelle les serveurs de signature d'AmidaWare avec un jeton | 0 € de licence | n/a | 0 € |
| Dépendance d'exécution à un tiers | **Oui, sur le composant le plus sensible** (signature de l'agent, prestataire américain) | Non | n/a | Non, si serveur auto-hébergé |
| Popularité / activité | Active | ~7 760 ★, dernier push **26/11/2026** | **Commits publics suspendus** | **131 639 ★**, dernier push **26/11/2026** ; serveur `rustdesk/rustdesk-server` 10 826 ★ |
| Langage | Python / Go | JavaScript (Node) | — | **Rust** |

*Sources : pour MeshCentral, lecture directe du dépôt cloné (références de ligne vérifiées, annexe A). Pour Tactical RMM, NetLock et RustDesk, relevés effectués lors de l'étude préparatoire du 26/11/2026 ; les fonctions annoncées de Tactical RMM proviennent de son README, non d'un test.*

## 3.2 Pourquoi aucun produit existant n'est adoptable

**Tactical RMM** couvre les quatre fonctions socle et c'est, fonctionnellement, le candidat le plus proche du besoin. Il est écarté pour une raison unique mais rédhibitoire : **sa licence n'est pas une licence libre et elle interdit exactement ce qu'Aidalinfo veut faire.** Elle autorise un MSP à héberger pour gérer les parcs de ses propres clients, mais interdit sans accord écrit préalable d'AmidaWare l'intégration dans un SaaS ou dans un produit, la revente, et jusqu'à « the offering of installation and/or configuration services ». L'objectif O8 est juridiquement bloqué, et l'objectif O2 est factuellement faux : on ne peut pas dire « c'est open source » d'un logiciel dont la licence énonce le contraire. S'y ajoute une **dépendance d'exécution à un prestataire américain sur le composant le plus privilégié du parc** : les agents Windows signés sont réservés aux sponsors, et la génération ou la mise à jour automatique d'un agent déclenche un appel aux serveurs de signature d'AmidaWare avec un jeton.

**NetLock RMM** a basculé en open-core en 2026, commits publics suspendus. Indépendamment de la qualité du produit, cette gouvernance contredit frontalement l'argument « code ouvert = on protège mieux les machines ».

**MeshCentral** est sous Apache-2.0, excellent sur son cœur de métier, mais il lui manque exactement deux des quatre fonctions socle, et il est écrit en JavaScript — hors de la trajectoire technique retenue (§4.1).

**RustDesk** est en Rust, AGPL-3.0, et fait remarquablement bien la prise en main. Mais il ne fait que ça : pas de modèle de parc administré, pas de groupes, pas de politiques, pas d'inventaire, pas d'exécution de tâches.

## 3.3 Ce qu'on en fait : deux implémentations de référence

La conclusion n'est pas « on dérive du moins mauvais », c'est **« on construit, en étudiant les deux projets qui ont déjà résolu chacune des deux moitiés du problème »** :

| Moitié du problème | Implémentation de référence | Ce qu'on y cherche |
|---|---|---|
| **Administration de parc** (enregistrement d'agents, groupes, droits, tâches, inventaire, mise à jour d'agents, modèle de données) | **MeshCentral** (Apache-2.0, JavaScript) | Section 4.3 |
| **Bureau distant** (capture d'écran, encodage, injection d'entrées, traversée de NAT, relais) | **RustDesk** (AGPL-3.0, **Rust**) | Section 4.4 |

Le commanditaire **exploite déjà un serveur RustDesk en production** (hôte dédié, SSH sur port non standard, compte de service distinct). Il connaît donc le produit de l'intérieur, ses forces et ses manques : c'est un atout d'étude réel, pas une lecture de documentation.

\newpage

# 4. Parti pris d'architecture

## 4.1 La décision, et comment lire les consignes antérieures

**Décision du commanditaire : tout en Rust, agent compris.** L'interface est en **Vue / Nuxt**. L'ensemble vit dans un **monorepo unique**.

Cette décision doit être lue avec la consigne initiale, qui était de « s'appuyer énormément sur le backend de MeshCentral ». Les deux ne se contredisent pas, à condition de préciser ce que « s'appuyer » veut dire. Le commanditaire l'a fait :

> « il faut s'appuyer sur MeshCentral pour voir comment ça fonctionne, mais il ne faut pas copier-coller son projet. »

**MeshCentral n'est donc pas une base de code dont on dérive : c'est une implémentation de référence qu'on étudie.** On en reprend les *mécanismes* — protocole d'agent, traversée de NAT, relais, poignée de main et certificats, auto-mise à jour, modèle de données — et non les *lignes*. Il en va de même pour RustDesk.

Deux positions intermédiaires ont été envisagées puis écartées : conserver le serveur MeshCentral Node comme moteur de prise en main et n'écrire en Rust que les fonctions neuves ; ou réimplémenter en Rust uniquement la partie serveur, en restant compatible au fil avec l'agent amont. Elles n'ont pas été retenues et ne sont pas rouvertes ici. La conséquence en charge est assumée et chiffrée en section 14.

**Ce que coûte cette décision, dit franchement.** Écrire l'agent *et* le serveur *et* la pile de bureau distant, c'est additionner les périmètres de RustDesk et de MeshCentral. Les points durs, nommés une fois pour toutes et traités chacun à sa place dans ce document :

| Point dur | Où il est traité |
|---|---|
| Capture d'écran et injection d'entrées, par système — **Wayland est le cas difficile sous Linux** | §4.5, §9.3 |
| Encodage vidéo et latence | §4.4, lot 4 |
| Traversée de NAT et relais | §4.3 mécanisme 3, §4.4 |
| Service Windows, démarrage au niveau système, exécution en `SYSTEM` | §4.5, §7.1 |
| Auto-mise à jour sûre des agents | §4.3 mécanisme 7, §7.1 |
| Signature de code, TCC et notarisation macOS | section 8, §9.3 |

**Ce que cette décision apporte, et ce n'est pas rien.** Rust produit un **binaire statique unique, sans dépendance d'exécution** — exactement ce qu'on veut d'un agent qu'on installe chez un client sans rien y pré-installer. La compilation croisée est native à l'outillage. Les erreurs sont des valeurs (`Result`), ce qui rend structurellement impossible le défaut le plus visible de l'implémentation de référence : **664 blocs `catch` vides sur 1 321 occurrences de `catch` dans le code serveur de MeshCentral, soit la moitié des erreurs silencieusement avalées** (§4.3, mécanisme 14).

## 4.2 Méthode d'étude et discipline anti-copie

Étudier une implémentation de référence est légitime. L'Apache-2.0 de MeshCentral autoriserait même la dérivation pure et simple, et l'AGPL-3.0 de RustDesk l'autoriserait sous copyleft — la licence de sortie recommandée étant l'AGPL-3.0 (section 10), un emprunt de code à RustDesk serait **licitement possible**. Le risque juridique est donc faible. La discipline reste néanmoins nécessaire, pour trois raisons qui ne sont pas juridiques :

1. Transposer littéralement du JavaScript en Rust produit du mauvais Rust.
2. Copier sans comprendre, c'est importer les défauts avec les qualités.
3. Un emprunt de code à RustDesk **verrouille définitivement l'AGPL-3.0** sur le fichier concerné et sur l'œuvre : c'est une décision à prendre consciemment, pas à subir.

**Règles de travail :**

- On lit l'implémentation de référence pour **documenter un mécanisme**, et le résultat de cette lecture est une note de spécification dans `docs/reference/`, pas un fichier source.
- Toute note cite ses sources sous la forme `fichier:ligne` — comme le fait ce document.
- Aucun fichier source du produit ne contient de code transposé ligne à ligne depuis une référence. Si un emprunt direct est jugé nécessaire (cas envisageable pour un algorithme d'encodage ou de poinçonnage NAT chez RustDesk), il fait l'objet d'une décision tracée, d'une attribution dans le fichier, et d'une mention dans `NOTICE`.
- Revue de code : la question « d'où vient ce code ? » fait partie de la grille de relecture.

## 4.3 Ce que MeshCentral nous apprend

Le tableau suivant est le cœur de l'analyse technique. Colonne 1 : le mécanisme. Colonne 2 : ce que l'implémentation de référence nous en apprend, avec sa source. Colonne 3 : ce qu'on en fait en Rust.

| # | Mécanisme | Ce que MeshCentral nous apprend (source vérifiée) | Ce qu'on fait en Rust |
|:--|:---------|:---------------------------------|:-----------------------|
| 1 | **Poignée de main et identité d'agent** | Échange binaire en 6 commandes (`meshagent.js:472-600`) : (1) l'agent envoie l'empreinte **SHA-384 du certificat TLS du serveur tel qu'il l'a vu** + un nonce de 48 octets, le serveur répond avec la même empreinte + son nonce ; (2) chaque partie envoie son certificat et une signature du `hash ‖ nonce agent ‖ nonce serveur` ; (3) l'agent déclare son groupe, sa version, sa plateforme, ses capacités ; (4) l'agent peut dire « j'ai déjà validé ton certificat » pour épargner une signature au serveur ; (5) il peut désigner le certificat serveur attendu ; (30) il annonce sa date de commit. **L'identité du poste est l'empreinte SHA-384 de la clé publique de son certificat** (`meshagent.js:544`) : aucun secret partagé à distribuer. Rejeu bloqué par masque de bits (`meshagent.js:474, 541, 563, 593`). | Protocole propre, mêmes propriétés : TLS mutuel, **épinglage du certificat serveur par l'agent**, identité dérivée de la clé publique, anti-rejeu. `rustls` pour TLS, clé générée sur le poste et jamais exportée. L'enrôlement initial se fait par jeton de groupe à durée limitée. |
| 2 | **Transport** | WebSocket sur TLS, point d'entrée `/agent.ashx` (`webserver.js:8138`). Choix pragmatique : un WebSocket sur 443 traverse les proxys d'entreprise là où un protocole propriétaire est bloqué. | **WebSocket sur TLS par défaut** (`tokio-tungstenite` 0.30.0), pour la même raison. **QUIC en option** (`quinn` 0.11.12) pour le flux de bureau distant, où la latence prime — à valider au jalon de bureau distant, car QUIC est fréquemment filtré en entreprise. |
| 3 | **Relais et traversée de NAT** | `meshrelay.js` (1 402 l.) : **l'agent initie toujours la connexion**, le serveur appaire les deux extrémités, et un canal multiplexé transporte un protocole numéroté. La liste est déclarée en clair (`meshrelay.js:42-57`) : 1 Terminal, 2 Desktop, 4 Registry, 5 Files, **6 Admin PowerShell**, 8 User Shell, **9 User PowerShell**, 10 Web-RDP, 11 Web-SSH, 12 Web-VNC, 13 Web-SSH-Files, 14 Web-TCP, 200 Messenger. **Aucun port entrant chez le client.** | Même principe, numérotation propre et **versionnée dès le jalon 0** (l'amont ne versionne pas la sienne). Le relais serveur est un service Rust dédié. Le poinçonnage pair-à-pair, quand il est possible, est étudié chez RustDesk (§4.4) — mais le relais serveur reste le chemin garanti. |
| 4 | **Modèle d'autorisation** | 23 droits exprimés en bits (`meshrelay.js:17-40`), de `MESHRIGHT_EDITMESH` à `MESHRIGHT_NOREGISTRY`, et surtout **un point de décision unique par protocole** : `isProtocolAllowedByRights()` (`meshrelay.js:70-78`). C'est ce qui rend le modèle auditable. | On reprend **le principe**, pas les valeurs : un type énuméré de capacités, une fonction de décision unique, et un test exhaustif couvrant chaque couple (capacité, protocole). Le masque de bits est remplacé par un type explicite : en Rust, il n'y a pas de raison de payer le coût de lisibilité d'un `0x00080000`. |
| 5 | **Multiplexage du bureau** | `meshdesktopmultiplex.js` (1 457 l.) : plusieurs spectateurs sur une même session sans multiplier la charge d'encodage côté agent. | À **prévoir dès la conception** du flux vidéo. Le rattraper après coup impose de refaire la chaîne d'encodage. |
| 6 | **Exécution de commandes** | Deux modes distincts, et c'est la bonne leçon : un **flux interactif** (protocoles 6 et 9 du relais) et une **tâche ponctuelle avec réponse** (`runcommands`, `meshuser.js:3242-3300` ; émission par le client : `{action:'runcommands', nodeids:[…], type: powershell?2:0, cmds:…, runAsUser:…}`, `meshctrl.js:1814`). La distinction administrateur / utilisateur connecté est portée par le protocole lui-même. | Les deux modes dès le départ : terminal interactif (PTY) et tâche avec capture de sortie, code de retour et horodatage. Contexte d'exécution explicite (`SYSTEM` ou utilisateur connecté) dans l'ordre, jamais implicite. |
| 7 | **Auto-mise à jour de l'agent** | Commandes binaires 10 à 14 (`meshagent.js:281-287`, `328-447`) : le serveur pousse le cœur, puis le binaire **par blocs**, et clôt en envoyant l'**empreinte SHA-384** attendue (`meshagent.js:427`). | Même principe, avec deux ajouts : vérification de l'empreinte **et** de la signature avant bascule ; bascule atomique avec **retour arrière** si le nouvel agent ne se reconnecte pas dans un délai donné. Un agent qui ne sait pas revenir en arrière est une panne de parc en puissance. |
| 8 | **Approvisionnement des binaires** | Le binaire de l'agent **n'est pas dans le dépôt** : `agents/agent-defaults.json` épingle `"repository": "Ylianst/MeshAgent"`, un `tag`, et pour chaque fichier son nom, sa **taille** et son **SHA-384**. Téléchargement depuis les publications GitHub (`agentbuilds.js:312`), validation (`agentbuilds.js:450`, `agentbuilds.js:492-495`). `agents/check-releases.js:25` refuse explicitement la publication d'un binaire dans le paquet npm : « Agent binaries must be release assets ». | Nos binaires sont produits par **notre** chaîne d'intégration continue, mais la discipline est la même : manifeste épinglant taille et empreinte, manifeste signé, et vérification au téléchargement comme à l'installation. |
| 9 | **Extensibilité de l'agent** | Enseignement majeur, et contre-exemple assumé : la logique de l'agent MeshAgent **n'est pas en C**. Le serveur pousse à la connexion un cœur JavaScript de **7 800 lignes** (`agents/meshcore.js`, commande binaire 10, `meshagent.js:281-287`), accompagné de **26 modules** (`agents/modules_meshcore/`) : `win-updates.js`, `win-wmi-fixed.js` (49 Ko), `win-registry-remote.js`, `win-terminal.js` (45 Ko), `win-virtual-terminal.js`, `win-info.js`, `win-securitycenter.js`, `win-volumes.js`, `linux-info.js`, `mac-info.js`, `sysinfo.js`, `util-agentlog.js`… L'agent est un **hôte de script**. C'est ce qui permet à l'amont d'ajouter une fonction sans recompiler ni re-signer. | **Décision inverse, assumée (N9) :** nos fonctions sont **compilées** dans l'agent Rust. Un interpréteur embarqué dans un processus `SYSTEM` est une surface d'attaque majeure et une complication de la chaîne de signature. On paie ce choix par des mises à jour d'agent plus fréquentes — d'où l'exigence d'un mécanisme de mise à jour irréprochable (mécanisme 7). À réexaminer après la v1. |
| 10 | **Fonctions socle déjà couvertes, et celles qui manquent** | Le PowerShell distant est **présent** (mécanisme 6). Les journaux d'événements sont **absents** : aucune occurrence de `eventlog`, `Get-WinEvent` ou `wevtutil` dans `agents/meshcore.js`. La gestion de correctifs est **en lecture seule** : `winupdates`, `winupdatesinstalled`, `winupdateshistory`, `winupdatesdedup` (`agents/meshcore.js:4979`) appellent `getAvailableUpdates`, `getInstalledUpdates`, `getInstalledUpdateHistory` (`agents/meshcore.js:6720-6774`) — **aucune installation**. | Confirme que deux des quatre fonctions socle sont à concevoir intégralement, et qu'aucune référence ne nous donnera la marche à suivre. Lots 3 et 5. |
| 11 | **Planification de tâches** | Piège à documenter : `taskmanager.js` est un **stub vide de 383 octets qui retourne `{}`**. Il n'est instancié que si `settings.taskmanager == true` (`meshcentral.js:1862-1864`), et l'action agent `script-task` y est routée (`meshagent.js:1855`) — vers rien. **La fonction n'existe pas** dans la référence. | Planificateur à écrire entièrement (lot 5) : fenêtres de maintenance, dépendances, relance, journal d'exécution. Ne pas croire que la référence l'a résolu. |
| 12 | **Modèle de données** | Huit moteurs supportés (`db.js:38-39`), schéma identique pour les SGBD relationnels (`db.js:811-816`) : six tables dont la forme est toujours `(clé, quelques colonnes d'index, doc JSON)`. **C'est un magasin de documents posé sur du SQL.** Pratique quand le schéma bouge, mauvais pour les requêtes métier. Rétention des événements : 20 jours par défaut (`db.js:46`). | **PostgreSQL seul, schéma relationnel et typé.** La référence nous apprend surtout ce qu'il ne faut pas faire : une colonne `doc JSON` opaque empêche de répondre à « quels postes de ce client ont telle version de tel logiciel ». Le JSON est réservé aux charges utiles réellement variables (par exemple le contenu brut d'un enregistrement d'événement Windows). |
| 13 | **Cloisonnement multi-clients** | Les `domains` sont chargés **depuis `config.json` au démarrage** (`meshcentral.js:1597-1605`) et ne sont pas créables à chaud. | Rédhibitoire pour un SaaS : on ne redémarre pas le serveur pour accueillir un client. **Organisations Better Auth**, créables à chaud (section 11). |
| 14 | **Ce qu'on ne reproduit pas** | `catch (ex) { }` **vides : 664**, sur **1 321** occurrences de `catch` — ~50 % des erreurs silencieusement avalées. **Aucun test serveur** : pas de section `scripts` dans `package.json`, aucun workflow de test parmi les 6 workflows GitHub (`codeql-analysis`, `docker-alpine`, `docker-debian`, `release`, `rerun`, `stale`). Aucun typage statique. `meshuser.js` : 802 `var` contre 3 `let`. Interface : **55 494 lignes** de Handlebars monolithique (`views/default.handlebars` 21 947 + `default3.handlebars` 25 124 + `default-mobile.handlebars` 8 423). Pilotes de base **installés par npm au démarrage** selon la configuration (`meshcentral.js:4591` pour `pg@8.16.3`, via `InstallModules()`, `meshcentral.js:4368`) — incompatible avec une image conteneur immuable. | Rust (erreurs par `Result`, pas de panne silencieuse), tests obligatoires dans le critère d'acceptation de chaque lot, binaires statiques, dépendances figées par `Cargo.lock` et `pnpm-lock.yaml`, interface Nuxt. **Ce n'est pas du code négligé** : les parties récentes sont soignées (commentaire sur la lisibilité de `/proc/<pid>/cmdline` dans `meshctrl.js:21-24`, vérification d'empreinte dans `agentbuilds.js`, anti-rejeu dans `meshagent.js`). C'est du code **sans garde-fou automatisé**, et c'est précisément ce qu'on ne veut pas reproduire. |
| 15 | **Ce qu'on n'étudie pas** | Intel AMT / vPro : `amtmanager.js` (3 232 l.), `amtprovisioningserver.js` (713), `amtscanner.js` (439), `amtscript.js` (477), `amtevents.js` (168), `amt-ider.js` (114), `mpsserver.js` (1 497), répertoire `amt/` (3 742) ≈ **10 382 lignes**, soit ~16 % du code serveur. Fédération : `multiserver.js` (703), `swarmserver.js` (434). | Hors périmètre (N3, N4). *Réserve honnête : l'accès hors bande d'AMT a une vraie valeur pour un MSP sur postes fixes. Décision à réexaminer après la v1, pas avant.* |

**Mesures de référence du dépôt étudié** (commandes en annexe A) : 63 322 lignes de JavaScript serveur sur 50 fichiers, dont `webserver.js` 11 426, `meshuser.js` 9 044, `meshcentral.js` 4 683, `db.js` 4 537, `meshctrl.js` 3 356 ; `agents/meshcore.js` 7 800 ; 17 dépendances npm déclarées ; `"node": ">=22.21.1"` ; MeshCentral 1.3.2.

## 4.4 Ce que RustDesk nous apprend

RustDesk est la seconde implémentation de référence, et pour la moitié « bureau distant » elle est au moins aussi importante que MeshCentral. **131 639 ★, écrit en Rust, AGPL-3.0, dernier push le 26/11/2026** ; le serveur `rustdesk/rustdesk-server` est à 10 826 ★, également AGPL-3.0.

C'est, littéralement, « la prise en main à distance en Rust, déjà résolue ». Les mécanismes à y étudier :

| Mécanisme | Ce qu'on y cherche |
|---|---|
| **Capture d'écran** | L'abstraction multiplateforme : comment une même interface sert DXGI/WGC sous Windows, ScreenCaptureKit sous macOS, X11 et Wayland sous Linux. C'est le point dur n°1 (§9.3). |
| **Encodage vidéo et latence** | Choix de codec, adaptation au débit, gestion des images clés, compromis qualité/latence. |
| **Injection d'entrées** | Clavier et souris par système, et les cas limites : bureau sécurisé Windows (`Ctrl+Alt+Suppr`, UAC), élévation, sessions verrouillées. |
| **Traversée de NAT** | Poinçonnage pair-à-pair et bascule sur relais, et le critère de bascule. |
| **Relais** | Architecture serveur en deux rôles (serveur de rendez-vous / serveur de relais) et ce que ça implique pour le dimensionnement. |
| **Ce qui « reste à désirer »** | Le commanditaire exploite déjà un serveur RustDesk. Son retour d'usage est une source de spécification de premier ordre, à **recueillir formellement au jalon 0** plutôt qu'à laisser à l'état d'impression. |

**Option à décider explicitement (jalon 0) :** emprunter du code à RustDesk. L'AGPL-3.0 l'autorise si l'œuvre résultante est sous AGPL-3.0 — ce qui est la licence de sortie recommandée (section 10). L'emprunt serait donc licite. Il **verrouille** cependant l'AGPL de façon définitive, y compris si le modèle économique évoluait. À trancher en connaissance de cause, pas par défaut.

**Piège de nommage vérifié, à ne pas répéter :** le crate `rustdesk` publié sur crates.io **n'a aucun rapport** avec le produit RustDesk (c'est un gestionnaire de fenêtres). Ne jamais le citer ni en dépendre.

## 4.5 Briques Rust retenues

Chiffres relevés sur crates.io et docs.rs le 26/11/2026. Les téléchargements sont des cumuls, donnés comme indicateur de maturité, pas comme argument.

| Besoin | Crate | Version | Téléchargements | Licence | Remarque |
|---|---|---|---|---|---|
| API Windows | `windows` | 0.62.2 (11/10/2026) | ~430 M | MIT OR Apache-2.0 | La fondation de tout le code Windows. |
| Service Windows | `windows-service` | 0.8.1 | ~10 M | — | Enregistrement et cycle de vie du service `SYSTEM`. |
| WMI | `wmi` | 0.18.4 | ~7,5 M | — | Inventaire, et **probablement** l'accès aux journaux d'événements (voir ci-dessous). |
| Capture d'écran Windows | `windows-capture` | 2.0.1 (08/08/2026) | 3 168 576 | MIT | Windows uniquement. |
| Capture multiplateforme | `xcap` | 0.9.10 (09/11/2026) | 3 146 011 | Apache-2.0 | Annonce « Linux (X11, Wayland), MacOS, Windows ». Mention « video recording (WIP) » : **la capture vidéo continue n'y est pas mature, à vérifier**. |
| Capture macOS | `screencapturekit` | 12.0.0 | 3 838 983 | — | Liaisons ScreenCaptureKit. Également `objc2-screen-capture-kit` 0.3.2 (1 575 369). Ce sont des **liaisons bas niveau**, pas des bibliothèques de capture complètes. |
| WebSocket | `tokio-tungstenite` | 0.30.0 | ~383 M | — | Transport agent par défaut. |
| QUIC | `quinn` | 0.11.12 | ~450 M | — | Option pour le flux de bureau distant. |
| SSH | `russh` | 0.65.4 | ~11,6 M | — | Si un accès SSH relayé est retenu (lot optionnel). |

**Deux réserves explicites, à ne pas gommer :**

1. **Journaux d'événements Windows — à vérifier.** La feature `Win32_System_EventLog` **existe bien** dans le crate `windows` 0.62.2 (relevée sur la page des features de docs.rs). En revanche, **la présence effective des fonctions `EvtQuery`, `EvtNext` et `EvtRender` dans ce module n'a pas pu être confirmée** : la page du module renvoie 404 sur docs.rs. À trancher au jalon 0 par un test de compilation d'une dizaine de lignes, ou par la documentation canonique `microsoft.github.io/windows-docs-rs`. **Voie de repli identifiée** : WMI (`Win32_NTLogEvent`) via le crate `wmi`, moins performant mais disponible. Ne pas écrire de ligne de planning sur cette fonction avant d'avoir tranché.
2. **Capture d'écran Linux — l'écosystème n'est pas mature.** `xcap` annonce Wayland, mais sa capture vidéo est marquée « WIP ». Les crates spécifiquement Wayland trouvés sont **très peu téléchargés** : `lamco-portal` 0.5.4 (4 978), `lamco-wayland` 0.11.4 (1 952), `pinray` 0.2.9 (2 212, annonce Wayland/PipeWire, X11, ScreenCaptureKit, DXGI/WGC). Le crate `scap` est à écarter : dernière publication le 04/08/2025, 76 234 téléchargements, pré-version depuis. **Conclusion : sous Linux, Wayland est à traiter comme un chantier distinct de X11, et c'est une des raisons de reléguer Linux après Windows (§9.4).**

**Choix d'accès à la base de données côté Rust — à décider au jalon 0.** `sqlx` (requêtes SQL vérifiées à la compilation) ou `SeaORM`. Critère : les services Rust n'ont pas besoin d'un ORM riche ; ils ont besoin que les requêtes soient correctes. Penchant vers `sqlx`, à confirmer.

## 4.6 Front, plan de contrôle, et couture vers les services Rust

### 4.6.1 Nuxt plutôt que Vue pur — et pourquoi

| | Vue pur | **Nuxt 4** |
|---|---|---|
| SSR | Inutile ici : la console est une application derrière authentification. | Inutile ici aussi. **Le SSR n'est pas l'argument.** |
| Better Auth | Impose de monter **un service d'authentification Node séparé** | **Vit dans Nitro**, le serveur intégré de Nuxt |
| Pile maison | Nuxt UI 4 est la bibliothèque de composants maison | Alignement direct |
| i18n FR/EN | À monter | Intégré |

**Décision : Nuxt 4 + Nuxt UI 4.** L'argument n'est pas le rendu serveur, dont la console n'a aucun besoin ; c'est que Better Auth vit dans Nitro. Choisir Vue pur obligerait de toute façon à monter un service d'authentification Node à côté : on perdrait la simplicité sans rien gagner. Le compromis est donc assumé et non caché.

### 4.6.2 La couture Better Auth ↔ services Rust

C'est une question d'architecture à part entière : **les services Rust doivent pouvoir faire confiance aux sessions émises par Nitro sans interroger la base ni rappeler Nitro à chaque requête.**

**Route recommandée : le plugin `jwt` de Better Auth.** Il expose `/api/auth/token` pour obtenir un jeton et `/api/auth/jwks` pour publier la clé publique. La documentation officielle indique que « the token can be verified in your own service, without the need for an additional verify call or database check ». Les services Rust récupèrent le JWKS, le mettent en cache, et vérifient la signature localement.

**Nuance à lever — à vérifier.** La documentation précise que **les jetons ne sont des JWT que dans certaines conditions ; sinon ils sont opaques**. Les conditions exactes n'ont pas été vérifiées dans cette étude. C'est un point bloquant pour l'architecture : si le jeton est opaque, la vérification locale est impossible et il faut rappeler Nitro. **À trancher au jalon 0 par un test réel**, pas par lecture.

**Alternative, moins bonne :** lire directement la table `session` en PostgreSQL depuis les services Rust. Elle fonctionne, mais elle couple les services Rust au schéma interne de Better Auth (qui change entre versions mineures), elle ajoute un aller-retour base à chaque requête, et elle contourne la logique de révocation et d'expiration portée par Better Auth. À ne retenir que si la route JWT se révèle impraticable.

**Ce qui circule.** Le jeton porte l'identité de l'utilisateur, l'organisation active et ses rôles. Les décisions d'autorisation fines (droits sur un groupe de machines) restent dans le service Rust, qui est le seul à connaître le modèle de parc. Le plan de contrôle ne décide pas à sa place.

## 4.7 Monorepo et intégration continue

### 4.7.1 Arborescence proposée

Un dépôt unique, portant à la fois un espace de travail **pnpm** et un espace de travail **Cargo** à la même racine.

```
<produit>/
├─ Cargo.toml                 # [workspace] members = ["crates/*"]
├─ pnpm-workspace.yaml        # packages: apps/*, packages/*
├─ package.json
├─ rust-toolchain.toml        # version de Rust figée
├─ apps/
│  └─ console/                # Nuxt 4 + Nuxt UI 4 + Better Auth (Nitro)
├─ crates/
│  ├─ agent/                  # binaire : l'agent, service SYSTEM
│  ├─ agent-windows/          # implémentations Windows
│  ├─ agent-linux/            # implémentations Linux (X11 / Wayland séparés)
│  ├─ agent-macos/            # implémentations macOS
│  ├─ protocol/               # types du protocole, partagés agent ⇄ serveur
│  ├─ server-gateway/         # terminaison des connexions d'agents
│  ├─ server-relay/           # relais et multiplexage
│  ├─ server-tasks/           # planificateur, paquets, correctifs
│  └─ server-api/             # API consommée par la console
├─ packages/
│  ├─ api-client/             # client TypeScript généré depuis le schéma
│  └─ shared/                 # types et utilitaires TypeScript partagés
├─ docs/
│  ├─ reference/              # notes d'étude des implémentations de référence (§4.2)
│  └─ adr/                    # décisions d'architecture
└─ .github/workflows/
```

**Décision à prendre sur l'agent (jalon 0) :** trois options étaient ouvertes — sous-module git vers MeshAgent, fork, ou consommation des binaires amont. **Aucune ne s'applique : l'agent est écrit par nous, en Rust, dans `crates/agent`.** Le sujet est clos par la décision P3 ; il est mentionné ici parce qu'il figurait dans les hypothèses antérieures.

**Génération du contrat d'API.** Le schéma de l'API est produit **depuis le Rust** (OpenAPI), et le client TypeScript (`packages/api-client`) en est généré. L'inverse — écrire le contrat à la main des deux côtés — garantit la dérive.

### 4.7.2 Intégration continue : compiler du Rust multi-cible et du TypeScript dans le même dépôt

C'est un sujet en soi, et il mérite d'être posé avant d'être subi.

| Contrainte | Réponse |
|---|---|
| Deux chaînes d'outils, deux caches (Cargo et pnpm) | Deux caches distincts, clés calculées sur `Cargo.lock` et `pnpm-lock.yaml`. Ne jamais mélanger. |
| Le Rust est lent à compiler ; le TypeScript est rapide | **Déclencher par chemin** : une modification sous `apps/` ne compile pas le Rust, et réciproquement. C'est le levier d'économie principal. |
| Compilation croisée vers 5-6 cibles | `cargo` compile en croisé nativement. **Mais** : les cibles Windows et Linux se compilent depuis Linux ; **macOS exige des exécuteurs macOS** (signature et notarisation, §9.3). Prévoir des exécuteurs hétérogènes. |
| Conventions maison | CI complète **uniquement sur PR vers `main`** et sur un **cron nocturne propre au projet** ; e2e dans son **propre** workflow ; **pas de release automatique** ; tests lancés localement avant chaque poussée. Conventions portées par le savoir-faire interne `pnpm-workspace-migration`. |
| Publication | Image conteneur pour le serveur ; binaires d'agent signés et publiés avec un **manifeste épinglant taille et empreinte** (§4.3, mécanisme 8). |

**À mesurer dès le jalon 0 :** le temps de compilation complet du Rust pour toutes les cibles. Si une CI complète dépasse ~20 minutes, elle cesse d'être utilisée et le projet perd son filet. C'est un critère d'exploitabilité, pas un détail.

## 4.8 Veille sur les implémentations de référence

On ne dérive pas des références, donc il n'y a pas de rebase à faire. Mais on en a étudié les mécanismes, et **un défaut de sécurité trouvé dans un mécanisme là-bas peut exister dans notre transposition ici.**

| Action | Fréquence |
|---|---|
| Abonnement aux avis de sécurité de MeshCentral, MeshAgent et RustDesk | Permanent |
| Pour chaque avis : évaluer si le mécanisme concerné a été transposé, et conclure par écrit — « non applicable » est une conclusion valable, mais elle doit être écrite | **Sous 72 h ouvrées** |
| `cargo audit` et `pnpm audit` | À chaque CI complète |
| Relecture du journal d'étude `docs/reference/` à la lumière des évolutions amont | Semestrielle |

\newpage

# 5. Nom du produit

## 5.1 « OpenDesk » n'est pas disponible

Le nom pressenti est déjà pris. **openDesk** est la suite bureautique souveraine allemande éditée par **ZenDiS** (Zentrum für Digitale Souveränität der Öffentlichen Verwaltung), alternative à Microsoft 365, publiée en version 1.0 en octobre 2024. Le conflit est direct : même secteur, même positionnement (alternative souveraine et libre à un produit propriétaire), visibilité européenne forte. **Le nom est à abandonner.**

## 5.2 Contraintes de nommage

- Ne reprendre ni « Mesh » ni « Desk » : confusion avec les implémentations de référence.
- Nom court, prononçable en français **et** en anglais, sans accent dans la forme technique (paquet, organisation GitHub, nom de domaine).
- Disponible simultanément : registre des marques (INPI classes 9 et 42, puis EUIPO), crates.io, npm, organisation GitHub, et au moins un nom de domaine.

## 5.3 Cinq pistes — **à vérifier, aucune n'est confirmée disponible**

| Piste | Forme technique | Idée | À vérifier |
|---|---|---|---|
| **Clairon** | `clairon` | Instrument d'appel et de relais. Court, sans sens informatique préexistant. | INPI 9/42, EUIPO, crates.io, npm, GitHub, domaines |
| **Lucarne** | `lucarne` | Petite fenêtre : la métaphore exacte de la prise en main à distance. | idem |
| **Écoutille** | `ecoutille` | Ouverture pratiquée pour accéder à l'intérieur. Forme technique sans accent. | idem |
| **Guérite** | `guerite` | Poste de garde : évoque la surveillance du parc et la sécurité. | idem |
| **Ardoise** | `ardoise` | Surface partagée sur laquelle deux personnes écrivent ensemble. | idem |

**Avertissement de méthode.** Ces cinq noms sont des pistes, pas des disponibilités constatées. Ils n'ont fait l'objet d'**aucune** recherche d'antériorité. À titre d'illustration de ce que coûte l'absence de vérification : « Hublot », qui serait une bonne métaphore, est une marque horlogère suisse du groupe LVMH — classe 14 et non classe 9, donc pas nécessairement bloquant, mais c'est exactement le type de conflit qu'une recherche d'antériorité révèle et qu'un dépôt sans recherche fait découvrir trop tard.

**Procédure avant tout usage public :** (1) recherche d'antériorité INPI classes 9 et 42, (2) recherche EUIPO, (3) `cargo search` et `npm view`, (4) disponibilité de l'organisation GitHub, (5) disponibilité des domaines, (6) recherche web « \<nom\> + software ». Budget indicatif d'un dépôt INPI : quelques centaines d'euros par classe (**hypothèse, à confirmer**). Tant que le nom n'est pas arrêté, le dépôt porte un nom de code interne.

\newpage
# 6. Périmètre fonctionnel par lots

## 6.1 Méthode

Priorisation **MoSCoW**. Par décision du commanditaire, **les treize lots sont en périmètre v1** : il n'y a plus de *Should* ni de *Could*. Seule subsiste la distinction *Must* / *Won't* (explicitement hors v1). Ce que cette décision coûte est dit au §6.3.

Chaque lot porte des **critères d'acceptation vérifiables** : une phrase qu'un relecteur peut exécuter et dont il peut dire « oui » ou « non ». Un critère qui n'est pas exécutable n'est pas un critère.

Les charges sont des **ordres de grandeur non engageants**, en semaines-personne, données en fourchettes larges. Elles supposent une équipe qui monte en compétence sur Rust au fil du projet. Elles ne constituent pas un devis.

**Règle transverse à tous les lots :** un lot n'est accepté que si ses tests automatisés passent en intégration continue. C'est la contre-mesure au défaut principal observé dans l'implémentation de référence (§4.3, mécanisme 14), et elle n'est pas négociable.

## 6.2 Les lots

### Lot 0 — Preuve de concept (jalon 0) · *Must*

**Objet.** Un agent Windows en Rust qui s'enregistre, remonte son inventaire, exécute du PowerShell et lit les journaux d'événements. **Sans bureau distant** — délibérément, parce que c'est le plus coûteux et que le reporter permet de valider le socle avant de s'y engager.

**Contenu :** service Windows en Rust tournant en `SYSTEM` ; enrôlement par jeton de groupe ; certificat généré sur le poste, identité dérivée de la clé publique ; WebSocket TLS avec épinglage du certificat serveur ; inventaire minimal (nom, OS, version, adresses) ; exécution d'une commande PowerShell avec capture de sortie et code de retour ; lecture paginée d'un journal d'événements ; serveur Rust minimal ; page de liste et page de détail en Nuxt.

**Critères d'acceptation :**
1. Un `.exe` **non signé** installé sur une VM Windows 11 apparaît dans la console en moins de 30 secondes.
2. La VM est redémarrée : l'agent se reconnecte seul en moins de 60 secondes.
3. `Get-Process | Select-Object -First 5` s'exécute depuis la console, la sortie et le code de retour sont affichés.
4. Les 50 derniers événements du journal *System* sont affichés, filtrables par niveau, avec pagination.
5. **La question `EvtQuery` est tranchée par écrit** (§4.5, réserve 1), avec la voie retenue et sa justification.
6. **La question du jeton Better Auth (JWT ou opaque) est tranchée par un test réel** (§4.6.2).
7. L'agent survit à la coupure brutale du serveur et se reconnecte à son retour.
8. Le temps de compilation complète en CI est **mesuré et consigné**.

**Charge indicative : 4 à 8 semaines-personne.**

### Lot 1 — Socle serveur et console · *Must*

**Contenu :** authentification Better Auth (plugins `organization` et `admin`), organisations et appartenances, groupes de machines, modèle d'autorisation (§4.3 mécanisme 4), inventaire complet, console Nuxt (liste, détail, recherche, filtres), i18n FR/EN, journal d'audit structuré, **gestion des listes d'IP par organisation** (interface et CLI, validation des CIDR, audit des modifications) et configuration du proxy de confiance (§7.6).

**La maquette fait foi pour la conception de la console** : `maquette/Modernisation-MeshCentral.zip` dans le dépôt, export Claude Design du 26/11/2026 (`myIT Prototype.dc.html`). *Réserve : son adhérence aux exigences fonctionnelles des lots 2, 3, 4 et 5 n'a pas été vérifiée ; un écart se traite avant le jalon 1, pas pendant.*

**Critères d'acceptation :**
1. Deux organisations coexistent ; un utilisateur de l'une **ne voit aucune machine** de l'autre, y compris par appel direct à l'API avec un identifiant deviné. *(Test automatisé obligatoire.)*
2. Les droits d'un rôle sont vérifiés par un test exhaustif couvrant chaque couple (capacité, action).
3. Toute action sensible produit une entrée d'audit horodatée, nommant l'acteur, la cible et le résultat.
4. La console est utilisable en français et en anglais, sans chaîne non traduite.
5. Un parc simulé de 100 machines s'affiche et se filtre en moins de 2 secondes.
6. **Une requête vers la console venant d'une IP non listée est rejetée, même avec un `X-Forwarded-For` forgé** (S14).
7. L'interface livrée est conforme à la maquette, ou tout écart est documenté et validé.

**Charge indicative : 7 à 14 semaines-personne** (dont 1 à 2 pour le filtrage par IP et les listes par organisation).

### Lot 2 — Exécution de commandes et terminal · *Must*

**Contenu :** les deux modes distingués par la référence (§4.3 mécanisme 6) — tâche ponctuelle avec capture de sortie, et terminal interactif (PTY). Contexte d'exécution explicite (`SYSTEM` ou utilisateur connecté). Exécution sur une sélection de machines. Bibliothèque de scripts réutilisables.

**Critères d'acceptation :**
1. Un script PowerShell de 50 lignes s'exécute sur 10 machines ; la console affiche, par machine, la sortie, le code de retour et la durée.
2. Un terminal interactif permet de lancer une commande qui demande une saisie et d'y répondre.
3. Un script qui ne se termine pas est interrompu depuis la console, et le processus distant est **effectivement** terminé (vérifié sur la machine cible). *(Windows : objet de travail, tous les descendants. Linux et macOS : l'interpréteur, son groupe et **tous ses descendants par filiation**, y compris ceux passés par `setsid` (#14) ; limite connue : un descendant déjà orphelin au moment de l'arrêt, par double `fork`, n'est plus rattaché à l'exécution et n'est pas terminé.)*
4. Le contexte d'exécution est affiché et journalisé pour chaque exécution.
5. Une commande lancée sur une machine hors ligne est signalée comme telle, et **pas** mise en file d'attente silencieusement.

**Charge indicative : 4 à 8 semaines-personne.**

### Lot 3 — Journaux d'événements Windows · *Must*

**Contenu :** consultation des journaux (*Application*, *System*, *Security*, journaux applicatifs), filtres par niveau, source, identifiant et plage de dates, pagination côté agent, export.

**Critères d'acceptation :**
1. Les quatre journaux standard sont consultables depuis la console.
2. Un filtre « erreurs des dernières 24 heures » renvoie un résultat en moins de 5 secondes sur un poste chargé.
3. **La pagination est faite côté agent** : une requête ne transfère jamais plus de N enregistrements, N étant configurable. *(Un journal Security peut contenir des millions d'entrées : sans ce garde-fou, la fonction est une attaque par déni de service sur son propre parc.)*
4. L'export produit un fichier exploitable (CSV ou JSON) avec les champs d'origine.
5. L'accès au journal *Security* est un droit distinct des autres journaux.

**Charge indicative : 3 à 6 semaines-personne.**

### Lot 4 — Bureau distant Windows · *Must*

**Contenu.** Le lot le plus coûteux, et celui qui porte le plus de risque technique. Capture d'écran, encodage, transport, injection clavier/souris, multi-écrans, presse-papiers, et le multiplexage de spectateurs **prévu dès la conception** (§4.3 mécanisme 5).

**Critères d'acceptation :**
1. Session de bureau sur une VM Windows 11 en 1920×1080, **latence perçue inférieure à 200 ms** sur un réseau local, mesurée et consignée.
2. La session fonctionne sans aucun port entrant ouvert chez le client, derrière un NAT symétrique.
3. Le clavier et la souris sont injectés, **y compris sur l'invite UAC et sur le bureau de connexion**. *(C'est le cas limite qui distingue un outil utilisable d'une démonstration.)*
4. Deux techniciens observent simultanément la même session sans doubler la charge CPU de l'agent (mesurée).
5. Le poste multi-écrans est géré : sélection de l'écran, et affichage de tous.
6. La session est journalisée dans l'audit : qui, quand, sur quelle machine, pendant combien de temps.
7. Un **consentement utilisateur** configurable par groupe est disponible (demande à l'utilisateur, notification, ou aucun).
8. **La jambe spectateur du relais est soumise au filtrage du plan opérateur** (§7.6) : une tentative d'ouverture de session depuis une IP non listée est rejetée.

**Charge indicative : 10 à 20 semaines-personne.** Fourchette large assumée : c'est le lot dont l'incertitude est la plus forte.

### Lot 5 — Déploiement de paquets et de correctifs · *Must*

**Contenu :** dépôt de paquets côté serveur, exécution côté agent, suivi de l'état d'installation par poste, correctifs Windows (déclenchement de l'installation — **absent de l'implémentation de référence**, §4.3 mécanisme 10), planificateur (**stub vide dans la référence**, mécanisme 11) avec fenêtres de maintenance, relance et journal d'exécution.

**Critères d'acceptation :**
1. Un paquet (`.msi`, `.exe` silencieux, ou via un gestionnaire de paquets) est publié et déployé sur un groupe ; la console affiche, par machine, l'état, le code de retour et la date.
2. Un déploiement échoué est **relancé** sans réinstaller sur les machines déjà traitées.
3. Une fenêtre de maintenance est respectée : un déploiement programmé à 22 h ne démarre pas à 14 h.
4. Les correctifs Windows en attente sont listés, et leur installation est **déclenchée** depuis la console.
5. Un déploiement sur 100 machines ne sature ni le serveur ni la liaison : le débit est limité et le nombre d'installations simultanées est plafonné.
6. Un paquet est retiré du dépôt sans casser l'historique des déploiements passés.

**Le gestionnaire de paquets Windows retenu (winget, Chocolatey, ou les deux) est à décider au jalon 0** : c'est un choix structurant pour la couverture logicielle et pour les dépendances d'exécution imposées aux postes.

**Charge indicative : 8 à 16 semaines-personne.**

### Lot 6 — Transfert de fichiers · *Must*

Dépôt et récupération de fichiers sur une machine ou un groupe, avec contrôle d'intégrité et journalisation.

**Critères :** un fichier de 500 Mo est transféré dans les deux sens, empreinte vérifiée ; un transfert interrompu reprend ou échoue proprement, jamais en laissant un fichier partiel à l'emplacement cible ; chaque transfert est audité.

**Charge indicative : 2 à 4 semaines-personne.**

### Lot 7 — Amorçage en ligne de commande · *Must*

**Contenu.** Exigence fonctionnelle de premier rang, pas une commodité : **l'installation doit être scriptable et reproductible de bout en bout, sans passer par l'interface.**

Enchaînement visé : installation auto-hébergée → **création du premier administrateur** → **création de l'organisation interne** (gratuite) → **création des organisations clientes** → génération des jetons d'enrôlement.

**Précision honnête sur ce qui vient de Better Auth et ce qui n'en vient pas.** La CLI de Better Auth s'invoque `npx auth@latest <commande>` et expose `generate`, `migrate`, `check` (et `check schema`), **`create-admin`**, `init`, `upgrade`, `info`, `secret`. Exemple réel : `npx auth@latest create-admin --email admin@example.com --name "Admin" --role admin`. **`create-admin` existe donc nativement. Mais il n'y a pas de commande native de création d'organisation.** La CLI demandée sera donc **en partie une CLI maison**, bâtie sur les API serveur des plugins `organization` et `admin`. Ne pas laisser croire que tout vient de Better Auth.

*Point à vérifier : le paquet npm `@better-auth/cli` est resté en 1.4.21, décalé par rapport au train 1.7.x. C'est pourquoi l'invocation recommandée est `npx auth@latest`. À confirmer avant d'en faire une dépendance d'installation.*

**Critères d'acceptation :**
1. Un script unique, lancé sur un serveur vierge, produit une installation fonctionnelle avec un administrateur, une organisation interne et une organisation cliente — **sans aucune interaction graphique**.
2. Le script est **idempotent** : relancé, il ne duplique rien et ne casse rien.
3. Aucun mot de passe ne transite par la ligne de commande. *(Leçon de l'implémentation de référence, qui documente explicitement que `/proc/<pid>/cmdline` est lisible par tous, `meshctrl.js:21-24`.)*
4. La procédure est exécutée de bout en bout par un relecteur externe, à partir de la seule documentation.

**Charge indicative : 2 à 4 semaines-personne.**

### Lot 8 — Signature de code, deux chemins · **reporté à une livraison séparée**

> **Décision du commanditaire (26/11/2026) : hors périmètre de cette livraison.** Les agents restent **non signés**. Pas d'autorité dédiée, pas d'Azure Artifact Signing, pas de distribution de racine sur les postes.
>
> **Ce qui est exigé malgré tout :** la chaîne de production des binaires porte une **étape de signature configurable, désactivée par défaut**, pour que la livraison suivante s'y branche sans refonte. Elle est documentée.
>
> **Conséquence assumée :** avertissement « éditeur inconnu » à l'installation, et faux positifs antivirus (§7.1). Les exclusions de politique à poser sur les machines de test sont documentées.
>
> Le contenu ci-dessous reste la spécification de la livraison à venir. La section 8 également.

**Exigence produit, pas recommandation d'exploitation.** Voir section 8. La stratégie de signature est **configurable, documentée et testée dans les deux modes**.

**Critères d'acceptation :**
1. Une installation par défaut, **sans aucun compte tiers**, produit des agents signés par une autorité **dédiée à la signature de code** générée localement (chemin A).
2. La racine de signature est **distincte** de la racine TLS/agent, avec son EKU contraint à `codeSigning`, vérifié sur le certificat émis.
3. Un script PowerShell fourni distribue cette racine sur un poste ; l'agent s'installe ensuite sans avertissement de signature.
4. Le chemin B (Azure Artifact Signing) est activable par configuration, et un agent ainsi signé s'installe sur un poste **hors du périmètre administré**, sans avertissement.
5. Les deux modes sont couverts par la recette avant toute mise en production.

**Charge indicative : 3 à 6 semaines-personne** — *hors périmètre de cette livraison, non comptée dans les totaux.*

### Lot 9 — Agent Linux · *Must*

Voir §9.4 pour la priorisation. **X11 et Wayland sont deux chantiers distincts** (§4.5, réserve 2).

**Critères :** l'agent s'installe en `.deb` et en `.rpm` sur les distributions **nommément supportées** ; les lots 1, 2, 5, 6 et 7 fonctionnent ; le bureau distant fonctionne sous X11 ; **le support Wayland fait l'objet d'une décision explicite** (supporté, partiellement supporté, ou non supporté — et dit publiquement).

**Charge indicative : 6 à 12 semaines-personne** (hors bureau distant Wayland, non chiffrable à ce stade).

### Lot 10 — Agent macOS · *Must*

Voir §9.3 : notarisation et TCC. **Ce lot a une dépendance externe forte** (MDM chez le client) qui doit être levée avant de l'engager.

**Charge indicative : 6 à 12 semaines-personne**, dont une part significative non technique (adhésion, certificats, profils).

### Lot 11 — Observabilité et exploitation · *Must*

Métriques Prometheus, journaux structurés, sauvegarde/restauration vérifiée, montée de version documentée.

**Critère central :** une restauration complète est **réalisée** sur un serveur vierge à partir d'une sauvegarde, et le parc se reconnecte. *(Une sauvegarde non restaurée n'est pas une sauvegarde.)*

**Charge indicative : 3 à 5 semaines-personne.**

### Lot 12 — Facturation SaaS · *Must*

Plugin Stripe de Better Auth, abonnement **par organisation**. Voir §11.3, et notamment la contrainte « un seul abonnement actif ou en essai par `referenceId` ».

**Charge indicative : 2 à 4 semaines-personne.**

### Lot 13 — Agent Android · *livraison séparée, après le lot 10*

Décision du commanditaire du 01/12/2026 (ADR 0020, option B). Le téléphone est **un agent comme les autres** : enrôlé dans une organisation, relié en permanence au relais, géré depuis la console. La prise en main est **accompagnée** : l'utilisateur l'accepte à chaque session (dialogue système `MediaProjection`), et le contrôle passe par un service d'accessibilité. iOS reste hors périmètre (N8).

**Distribution : APK servi par le serveur du produit**. La console pousse les mises à jour ; Android demande une confirmation à l'utilisateur pour les installer, au moins la première fois (ADR 0020, « Décision du commanditaire »). **En plus, une version Google Play** (AAB, même nom de paquet et même clé), mise à jour par le Play Store et non par la console (ADR 0020, « Seconde voie : Google Play », 03/12/2026). Une seule clé de signature, stable pour toute la vie du produit (`RMM_ANDROID_SIGNING_*`).

**Ordre de travail :**
1. **Protocole, tolérance** : la passerelle refuse explicitement un agent plus récent qu'elle ne sait pas lire, et ignore les capacités inconnues. Livrée seule, et déployée sur les serveurs **avant** tout agent Android.
2. **Protocole, Android** : famille `android`, capacités mobiles, contrôles tactiles (toucher, glisser, appui long, Retour, Accueil, Récents, texte du champ actif), demande de session avec accord, refus et vue seule.
3. **Serveur et console** : enrôlement par QR code, fiche d'un téléphone (modèle, version d'Android, batterie, stockage, réseau, correctif de sécurité), visualiseur tactile, signal « demande d'aide », publication de l'APK et suivi des mises à jour par appareil. Chaque table nouvelle entre dans le test C3.
4. **Note d'étude** `docs/reference/` sur le client Android de RustDesk, avant tout code de l'agent (§4.2).
5. **Agent Android** : interface Kotlin, cœur Rust chargé par JNI (`rmm-protocol`), NDK dans l'image de construction.

**Critères d'acceptation :**
1. Un téléphone enrôlé par QR code apparaît dans la console de son organisation, et dans aucune autre (C3).
2. Une prise en main demandée depuis la console s'affiche sur le téléphone, même verrouillé ; refusée ou sans réponse, rien n'est capturé.
3. Toucher, glisser, appui long, Retour, Accueil, Récents et saisie de texte fonctionnent ; en vue seule, toute commande est refusée.
4. Une nouvelle version publiée par le serveur arrive sur le téléphone ; la console montre l'état de chaque appareil (à jour, en attente de l'utilisateur, en échec).
5. **Le test réel de l'ADR 0020 est joué** sur un Pixel et un Samsung (parcours d'installation par fichier, injection, mesures sur 15 minutes, verrouillage et appel entrant). Aucun APK n'est publié par le serveur avant.

**Charge indicative : 8 à 16 semaines-personne**, hors la variante de repli du protocole (quelques jours).

### Hors v1 — *Won't*

Intel AMT / vPro ; fédération inter-serveurs ; système de plugins ; agent iOS ; ticketing, CMDB, supervision, antivirus managé ; moteur de script embarqué dans l'agent ; application de bureau pour le technicien.

## 6.3 Récapitulatif

| Lot | Priorité | Charge indicative (sem.-pers., **non engageant**) |
|---|---|---|
| 0 — Preuve de concept | Must | 4 – 8 |
| 1 — Socle serveur et console | Must | 7 – 14 |
| 2 — Commandes et terminal | Must | 4 – 8 |
| 3 — Journaux d'événements | Must | 3 – 6 |
| 4 — Bureau distant Windows | Must | **10 – 20** |
| 5 — Paquets et correctifs | Must | 8 – 16 |
| 6 — Transfert de fichiers | Must | 2 – 4 |
| 7 — Amorçage CLI | Must | 2 – 4 |
| 8 — Signature de code | *livraison séparée* | *3 – 6* |
| 9 — Agent Linux | Must | 6 – 12 |
| 10 — Agent macOS | Must | 6 – 12 |
| 11 — Observabilité | Must | 3 – 5 |
| 12 — Facturation SaaS | Must | 2 – 4 |
| 13 — Agent Android | *livraison séparée* | *8 – 16* |
| *Sous-total Windows (jalons 0 à 3), pour mémoire* | | *37 – 74* |
| **Total engagé dans cette livraison** | | **57 – 113** |

**Ce que le périmètre v1 complet engage.** Le total n'est plus un sous-ensemble Windows mais **l'intégralité moins le lot 8 : 57 à 113 semaines-personne**, hors montée en compétence Rust — soit, à une personne à plein temps, de l'ordre de **1,1 à 2,2 années-personne**. Le sous-total Windows reste affiché pour mémoire, mais il ne constitue plus un point d'arrêt possible.

**Conséquence asymétrique, à assumer.** En périmètre réduit, si l'écosystème Wayland ne suivait pas (R3) ou si un client n'avait pas de MDM (R4), les lots 9 et 10 glissaient après la v1 sans empêcher de livrer. **Ce n'est plus le cas : ces deux risques conditionnent désormais la date de la v1 elle-même.** Ce sont les deux endroits où l'écosystème ou le client peuvent bloquer le projet sans qu'on y puisse rien.

**Avertissement.** Ces chiffres sont des ordres de grandeur, donnés pour situer l'échelle du projet, **non pour planifier**. Leur fourchette est volontairement large (facteur 2) parce que l'incertitude est réelle, notamment sur le lot 4. Ils ne tiennent pas compte de la montée en compétence Rust, qu'il faut ajouter et qui n'est pas chiffrée ici. **Le jalon 0 existe précisément pour resserrer ces fourchettes** avant tout engagement.

\newpage

# 7. Exigences non fonctionnelles

## 7.1 Sécurité

L'agent tourne en `SYSTEM` sur chaque poste administré. C'est le composant le plus privilégié du parc, et c'est le point de départ de toute exigence de sécurité.

| # | Exigence | Vérification |
|---|---|---|
| S1 | **Surface d'attaque minimale de l'agent.** Aucun port d'écoute entrant. Toute connexion est sortante et initiée par l'agent. | Analyse de ports sur un poste équipé : aucun port ouvert par l'agent. |
| S2 | **Pas de moteur de script embarqué** (N9). Les fonctions sont compilées. | Revue de code et inventaire des dépendances. |
| S3 | **Chiffrement de bout en bout du transport.** TLS 1.3, épinglage du certificat serveur par l'agent (§4.3 mécanisme 1). | Test d'interception : un proxy TLS d'entreprise doit faire **échouer** la connexion, pas la laisser passer. |
| S4 | **Identité non transférable.** La clé privée de l'agent est générée sur le poste et ne le quitte jamais. L'identité est l'empreinte de la clé publique. | Revue de code ; inspection du stockage de la clé. |
| S5 | **Enrôlement contrôlé.** Jeton de groupe à durée et à nombre d'usages limités, révocable. | Un jeton expiré est refusé ; un jeton révoqué est refusé. |
| S6 | **Mise à jour d'agent sûre.** Vérification d'empreinte **et** de signature, bascule atomique, **retour arrière** si l'agent ne se reconnecte pas. | Test : un binaire volontairement corrompu est refusé ; un binaire qui plante déclenche le retour arrière. |
| S7 | **Cloisonnement multi-clients.** Une organisation ne peut accéder à aucune ressource d'une autre, y compris par appel direct à l'API avec un identifiant deviné. | **Test automatisé obligatoire**, exécuté à chaque CI. Voir §7.5. |
| S8 | **Journal d'audit non répudiable.** Toute action sensible (prise en main, exécution, déploiement, lecture de journal *Security*, changement de droits) est horodatée et attribuée. Rétention configurable. | Scénario de recette : retrouver qui a pris la main sur quelle machine, quand, et pendant combien de temps. |
| S9 | **Consentement utilisateur configurable** par groupe pour la prise en main. | Les trois modes (demande, notification, aucun) sont testés. |
| S10 | **Moindre privilège côté console.** Le rôle par défaut d'un technicien ne donne pas le droit de modifier les droits. | Test exhaustif du modèle d'autorisation (§4.3 mécanisme 4). |
| S11 | **Secrets.** Aucun secret dans le code, aucun mot de passe en argument de ligne de commande (`meshctrl.js:21-24`), chiffrement au repos des jetons en base. | Analyse de secrets en CI. |
| S12 | **Dépendances.** `cargo audit` et `pnpm audit` à chaque CI complète. Verrous (`Cargo.lock`, `pnpm-lock.yaml`) engagés. **Aucune installation de dépendance au démarrage** (contre-exemple : `meshcentral.js:4591`). | CI. |
| S13 | **Revue de sécurité avant mise en production**, selon la grille interne Aidalinfo. | Compte rendu écrit. |
| S14 | **Le plan opérateur est restreint par IP source** (§7.6), sur une liste de CIDR **par organisation**. Filtrage appliqué **deux fois** : au proxy inverse et dans l'application. L'application ne lit l'IP du client qu'à travers un **saut de proxy déclaré de confiance**. | Test automatisé à chaque CI : une requête venant d'une IP non listée et portant un `X-Forwarded-For` forgé pointant une IP listée est **rejetée**. |

**Faux positifs antivirus — à traiter, pas à espérer résoudre.** Un agent de prise en main à distance présente les comportements exacts d'un outil d'accès distant malveillant : exécution en `SYSTEM`, capture d'écran, injection d'entrées, connexion sortante persistante, exécution de commandes. **La signature de code ne règle pas ce problème** : les moteurs heuristiques signalent le comportement, pas l'absence de signature. C'est un problème connu de ce type d'outil. La réponse est opérationnelle : exclusions de politique documentées (Defender et principaux antivirus du parc), procédure de soumission aux éditeurs, et information du client **avant** le déploiement. À budgéter comme une charge récurrente d'exploitation, pas comme un incident.

## 7.2 Performance et dimensionnement

**La cible est d'environ 100 agents.** Ce chiffre est une décision, et il doit être écrit noir sur blanc parce qu'il protège le projet de la sur-ingénierie.

| Horizon | Posture |
|---|---|
| **~100 agents** | **On dimensionne pour ça.** Instance unique + PostgreSQL. Point de départ. |
| **~1 000 agents** | **On conçoit pour pouvoir y arriver sans réécriture** : pas d'hypothèse « tout tient en mémoire », pagination systématique, requêtes indexées, découplage des services Rust. |
| **~10 000 agents** | **On n'architecture pas pour ça (N4).** Pas de sharding, pas de file de messages distribuée, pas de multi-région. Ce serait un autre projet. |

L'implémentation de référence tient déjà cet ordre de grandeur sur une instance modeste, avec une base documentaire sur SQL et aucun service séparé. C'est l'argument à opposer à toute proposition de sur-ingénierie : **la preuve est faite qu'une architecture simple suffit à 100 agents.**

| # | Exigence | Mesure |
|---|---|---|
| P1 | 100 agents connectés simultanément sur **2 vCPU / 4 Go** | Jalon de charge, agents simulés |
| P2 | Une session de bureau distant : **latence perçue < 200 ms** en réseau local | Mesurée et consignée (lot 4) |
| P3 | 5 sessions de bureau simultanées sans dégradation perceptible | Mesurée |
| P4 | Liste de 100 machines affichée et filtrée en **< 2 s** | Mesurée |
| P5 | Déploiement sur 100 machines : débit limité, simultanéité plafonnée, configurable | Mesurée |
| P6 | Reconnexion d'un parc de 100 agents après redémarrage serveur : **< 5 min**, sans effondrement | Mesurée |

**Garde-fou à poser dès maintenant.** Toute proposition de composant distribué (file de messages, cache réparti, second service de base) doit être **justifiée par une mesure**, pas par une anticipation. En l'absence de mesure, elle est refusée au titre de N4.

## 7.3 Exploitabilité

| # | Exigence |
|---|---|
| E1 | **Déploiement par conteneur.** Image unique, configuration par variables d'environnement, aucune installation de dépendance au démarrage. Cible : Coolify en préproduction, Kubernetes en production. |
| E2 | **Migrations de base automatiques et réversibles**, exécutées au démarrage, journalisées. |
| E3 | **Métriques Prometheus** : agents connectés, sessions actives, tâches en cours, erreurs, latences. |
| E4 | **Journaux structurés** (JSON), niveaux configurables, exploitables par Loki. |
| E5 | **Sonde de vivacité et sonde de disponibilité** distinctes. |
| E6 | **Montée de version sans interruption des agents** : un agent déconnecté pendant une montée se reconnecte seul. |
| E7 | **Documentation d'exploitation** : installation, configuration, sauvegarde, restauration, montée de version, diagnostic. Testée par un relecteur externe. |
| E8 | **Procédure de reprise écrite et répétée** en cas de verrouillage par une liste d'IP erronée (§7.6). La CLI du lot 7, exécutée sur le serveur, contourne la liste par construction : c'est le chemin de reprise. Jouée pour de vrai à chaque jalon. |

## 7.4 Sauvegarde et restauration

| # | Exigence |
|---|---|
| B1 | Sauvegarde complète : base PostgreSQL + matériel cryptographique (racines, clés de signature) + configuration. |
| B2 | **Le matériel cryptographique est le point critique.** Perdre la racine de signature oblige à redéployer tous les agents. Il est sauvegardé séparément, chiffré, et sa restauration est testée indépendamment. |
| B3 | **Restauration testée, pas seulement documentée** : une restauration complète sur serveur vierge est réalisée à chaque jalon, et le parc se reconnecte. |
| B4 | Objectifs à arbitrer avec le commanditaire : RPO ≤ 24 h et RTO ≤ 4 h en première approche (**hypothèse à confirmer**). |

## 7.5 Cloisonnement multi-clients — le point d'architecture le plus délicat

Un MSP gère des parcs de clients **concurrents entre eux**. Une fuite inter-clients n'est pas un incident technique : c'est une rupture de contrat.

L'implémentation de référence cloisonne par `domains`, chargés depuis `config.json` **au démarrage** (`meshcentral.js:1597-1605`), non créables à chaud. Pour un SaaS, c'est rédhibitoire : on ne redémarre pas le serveur pour accueillir un client.

**Modèle retenu :** l'organisation Better Auth est l'unité de cloisonnement. Elle est créée à chaud, elle porte ses membres, ses rôles, ses groupes de machines et, le cas échéant, son abonnement.

| # | Exigence |
|---|---|
| C1 | **Toute requête porte une organisation.** Il n'existe pas de chemin de code où l'organisation est implicite ou optionnelle. |
| C2 | **Filtrage au niveau de la couche d'accès aux données**, pas dans chaque gestionnaire. Une requête sans organisation ne compile pas, ou échoue systématiquement. |
| C3 | **Test automatisé d'étanchéité**, exécuté à chaque CI : un utilisateur de l'organisation A tente d'accéder à chaque type de ressource de l'organisation B, par identifiant direct. Toutes les tentatives échouent. |
| C4 | Un agent appartient à **une et une seule** organisation. Le changement d'organisation est une opération tracée et explicite. |
| C5 | Le journal d'audit est cloisonné de la même façon. |

**Décision à prendre (jalon 0) :** base unique avec filtrage applicatif, ou schéma PostgreSQL par organisation. La première est plus simple et suffit à l'échelle visée ; la seconde donne une garantie structurelle plus forte mais complique les migrations. **Penchant pour la première, avec C2 et C3 comme contreparties non négociables.**

## 7.6 Exposition réseau : séparer le plan agent du plan opérateur

Le produit expose deux surfaces dont les besoins d'exposition sont **opposés**, et les confondre revient à exposer la plus sensible des deux.

### Le principe : on découpe par **qui se connecte**, pas par ce que fait le point d'entrée

| Qui se connecte | Exposition | Quoi |
|---|---|---|
| **Un agent** | **Ouverte à toute IP** | Enrôlement, session agent, **jambe agent du relais**, téléchargement des binaires de mise à jour |
| **Un humain opérateur** | **Restreinte par liste d'IP** (S14) | Console, API de la console, et **jambe spectateur du relais** |

Un agent vit sur le réseau d'un client, derrière une IP qui n'est ni connue ni stable : sa surface doit rester ouverte. Un opérateur, lui, se connecte depuis un nombre restreint d'endroits.

> **Le piège à ne pas créer.** Une session de bureau distant a **deux jambes** qui aboutissent toutes les deux au relais : celle de l'agent, et celle du navigateur du technicien. Raisonner en « l'interface est restreinte, le reste est ouvert » laisse la jambe spectateur ouverte — c'est-à-dire un canal authentifié mais non restreint vers le bureau d'un poste client, soit exactement le trou que la mesure visait à fermer. **La jambe spectateur appartient au plan opérateur.**

### Deux écouteurs, pas un filtre de chemin

**Exigence structurelle :** `agents.<domaine>` et `console.<domaine>` sont **deux écouteurs distincts**, et l'écouteur console n'expose **aucun** point d'entrée agent, même non filtré.

Un filtrage par préfixe de chemin échoue **en s'ouvrant** : une seule route oubliée lors d'un ajout et le contournement est total, silencieux, et personne ne relit le filtre. Deux noms d'hôte, ce sont deux règles de proxy inverse qu'un humain peut auditer d'un coup d'œil.

*Ce découpage n'est pas une invention : l'implémentation de référence distingue déjà les deux plans dans sa configuration, avec `agentAllowedIP`, `agentBlockedIP`, `userAllowedIP` et `userBlockedIP` (vérifié dans `meshcentral-config-schema.json`). Ce que nous ajoutons, c'est la gestion **par organisation** et la double application.*

### Ce que ce filtrage apporte, et ce qu'il n'apporte pas

La prise en main à distance est déjà protégée par ailleurs : l'agent initie toujours la connexion et n'ouvre aucun port entrant (S1), le transport est en TLS mutuel avec épinglage du certificat serveur (S3), et l'identité du poste dérive de sa propre clé (S4). Ce que le filtrage par IP ajoute, c'est **un facteur de localisation sur le chemin d'un attaquant vers la console**. Il répond au scénario « les identifiants d'un technicien fuitent » : voler un mot de passe ne suffit plus, il faut aussi être sur le bon réseau.

**Ce n'est pas de l'authentification.** Une IP listée ne vaut pas une identité : le filtrage se superpose à l'authentification et aux droits, il ne les remplace jamais, et aucun point d'entrée sensible ne doit être protégé par la seule liste d'IP.

**Mode d'échec principal, à traiter explicitement.** L'en-tête `X-Forwarded-For` est déclarable par l'appelant. Une application qui le lit naïvement transforme la liste en formalité : il suffit d'envoyer le bon en-tête. D'où l'obligation, dans S14, de ne lire l'IP qu'à travers un saut de proxy explicitement configuré comme de confiance — et d'en faire un test automatisé, parce que cette défaillance est silencieuse.

Risque de verrouillage et de dérive de la liste : voir **R11**. Chemin de reprise : voir **E8**.


\newpage

# 8. Signature de code et chaîne de confiance

> **Reportée à une livraison séparée** (lot 8). Cette section reste la spécification de cette livraison à venir ; dans la livraison en cours, les agents ne sont pas signés.

## 8.1 Deux chemins, au même rang

**Exigence produit :** le produit supporte **deux stratégies de signature**, configurables, documentées et **testées toutes les deux** (lot 8). Ce n'est pas une recommandation assortie d'une note de bas de page : ce sont deux options de déploiement de premier rang.

La raison tient au modèle : le produit est **entièrement libre et auto-hébergeable**. La majorité des auto-hébergeurs n'auront ni abonnement Azure, ni entité éligible. Le chemin A doit donc **fonctionner parfaitement sans aucun compte tiers**, et le chemin B être une option documentée.

## 8.2 Deux notions à ne pas confondre

Cette distinction commande toute la section, et elle est mal comprise en général.

- **Authenticode** = la validité technique de la signature. Vérifiée par Windows à partir du magasin de certificats du poste.
- **SmartScreen** = la réputation du binaire dans le nuage Microsoft. Indépendante de la validité de la signature.

**SmartScreen ne se déclenche que sur les fichiers portant le Mark-of-the-Web**, c'est-à-dire téléchargés via un navigateur. **Un agent poussé par GPO, par Intune, par script ou par mise à jour automatique n'a pas de Mark-of-the-Web : SmartScreen est hors du circuit.**

Conséquence directe : **si l'agent n'est jamais téléchargé via un navigateur, la confiance publique n'apporte rien** — et le chemin A suffit. C'est le critère de décision du §8.5.

## 8.3 Chemin A — autorité locale dédiée (le défaut du produit)

**Principe.** Le serveur génère sa propre autorité de signature de code au premier démarrage et signe les agents qu'il produit. C'est ce que fait l'implémentation de référence : elle crée `codesign-cert-public.crt` / `codesign-cert-private.key` depuis sa racine, avec l'extension `{ codeSign: true }` (`certoperations.js:1198-1205`).

**Coût : 0 €. Aucun compte chez un tiers. Fonctionne dès l'installation.**

**Contrepartie, et elle doit être dite clairement :** il faut distribuer la racine sur les postes (GPO, Intune, ou script PowerShell d'amorçage). Cela n'est valable que **sur les machines dont l'exploitant contrôle le magasin de confiance**.

> **Le piège à ne pas reproduire.** L'implémentation de référence émet le certificat de signature **depuis sa racine générale**, celle qui émet aussi les certificats TLS et les certificats d'agent. Distribuer cette racine sur les postes du parc reviendrait à **transformer un serveur compromis en autorité de certification capable d'intercepter le trafic TLS de tout le parc.** C'est inacceptable.

**Exigence produit qui en découle : une racine de signature de code dédiée, avec EKU contraint à `codeSigning`.** Windows applique le chaînage d'EKU : une racine contrainte à `codeSigning` ne peut pas servir à émettre un certificat TLS valide. C'est cette contrainte qui rend la distribution de la racine acceptable.

**Format attendu, vérifié dans l'implémentation de référence** (utile si l'on fournit un certificat externe à MeshCentral, et bonne spécification pour notre propre format) : dans `agentsigningcert.pem` (`meshcentral.js:3382`, `meshcentral.js:3777`), le **premier bloc `CERTIFICATE` est la feuille**, les suivants constituent la **chaîne embarquée dans la signature**, et il doit y avoir **exactement une clé privée** — `if ((certs.length == 0) || (keys.length != 1)) return;` (`authenticode.js:120`). Les en-têtes `BEGIN RSA PRIVATE KEY` et `BEGIN PRIVATE KEY` (PKCS#8) sont tous deux acceptés (`authenticode.js:108-117`).

## 8.4 Chemin B — Azure Artifact Signing (confiance publique)

**Principe.** La clé est détenue dans un HSM Microsoft (FIPS 140-3 niveau 3). La signature est « content-confidential » : **seul le condensat quitte le serveur**, jamais le binaire.

**Tarifs officiels, relevés via l'API de tarification Azure le 26/11/2026, en EUR HT :**

| Formule | Prix | Quota | Profils de certificat |
|---|---|---|---|
| **Essentiel** | **8,97 €/mois** (~108 €/an) | 5 000 signatures/mois | 1 de chaque type |
| Premium | 89,76 €/mois (~1 077 €/an) | 100 000 signatures/mois | 10 |
| Dépassement | **0,0045 €/signature** | — | — |

**Facturation dès la création du compte**, indépendamment de l'usage.

**Éligibilité — à confirmer.** Organisations de l'UE, des États-Unis, du Canada et du Royaume-Uni, avec un **historique vérifiable d'au moins 3 ans**. **Les sources divergent sur la liste exacte des pays : à confirmer sur la documentation Microsoft avant tout engagement.**

**Horodatage obligatoire.** Les certificats émis ont une durée de vie très courte. Sans horodatage, la signature cesse d'être valide dès l'expiration du certificat. Horodateur Microsoft : `http://timestamp.acs.microsoft.com`.

**Outillage depuis Linux.** `signtool` n'est pas disponible. Les outils sont **`jsign`** (Java) ou **`AzureSignTool`** (.NET). *Le nom exact du type de magasin à passer à `jsign` pour Azure Artifact Signing n'a pas été vérifié dans cette étude : à relever dans la documentation de `jsign` avant d'écrire le script. Ne pas l'inventer.*

**Contexte réglementaire, qui explique pourquoi il n'y a pas de troisième chemin.** Depuis juin 2023, le CA/Browser Forum impose que la clé privée d'un certificat de signature publiquement reconnu — **OV comme EV** — réside dans du matériel certifié (jeton USB ou HSM). **Un fichier `.pfx` posé sur un serveur de compilation n'est plus possible.** Le chemin B est donc, en pratique, la seule forme viable de confiance publique pour une signature automatisée.

**Point d'accroche dans l'implémentation de référence**, utile comme spécification : `settings.externalsignjob` lance un script externe avec le chemin du binaire en argument, via `spawnSync(..., { shell: true })` (`meshcentral.js:3689-3711`).

> **Piège vérifié, à ne pas reproduire.** Ce script est appelé **dans le rappel de la signature interne** (`meshcentral.js:3592`). Le binaire transmis est donc **déjà signé** avec le certificat auto-signé. Le script doit **remplacer** la signature (`jsign --replace`, ou `osslsigncode remove-signature` d'abord), pas en ajouter une.
>
> Second constat : `externalsignjob` **n'apparaît pas dans `meshcentral-config-schema.json`** (0 occurrence, recherche insensible à la casse). C'est un point d'extension réel mais non documenté. **Dans notre produit, la stratégie de signature est un paramètre de configuration documenté et validé par schéma.**

## 8.5 Quel chemin, pour quel contexte

| Contexte | Chemin | Pourquoi |
|---|---|---|
| Parc administré, agent poussé par GPO / Intune / script | **A** | Pas de Mark-of-the-Web ⇒ SmartScreen hors circuit. La confiance publique n'apporte rien. Coût 0. |
| Auto-hébergement par un tiers, sans abonnement Azure | **A** | Seule option praticable. Doit fonctionner parfaitement (exigence produit). |
| Agent téléchargé par l'utilisateur final via un navigateur | **B** | Mark-of-the-Web présent ⇒ SmartScreen actif. Le chemin A affichera un avertissement. |
| Installation hors du périmètre administré (poste non joint, intervention ponctuelle, BYOD) | **B** | Le magasin de confiance du poste n'est pas sous contrôle. |
| Offre SaaS hébergée par Aidalinfo | **B**, avec la réserve du §13 (risque R7) | Les clients sont hors du périmètre administré d'Aidalinfo. |

**Possession de la clé.** Chemin A : l'exploitant détient sa clé, et toute la responsabilité qui va avec (§7.4, B2). Chemin B : **l'exploitant possède l'identité du certificat, pas la clé**, qui est opérée par Microsoft. C'est un arbitrage souveraineté / commodité à poser au client, pas à trancher à sa place.

## 8.6 Ce que la signature ne règle pas

Voir §7.1 : les faux positifs antivirus sur un agent d'accès distant relèvent de l'heuristique comportementale, pas de la signature. Ils se traitent par exclusions de politique. **Ne pas vendre la signature comme la solution à ce problème.**

\newpage
# 9. Builds multiplateformes

## 9.1 Lever l'ambiguïté avant tout le reste

« Un build pour Windows / macOS / Linux » peut désigner trois choses distinctes. Cette section commence par le dire, parce que confondre les trois est une source classique de dérive de périmètre.

| | Hypothèse de travail retenue | Statut |
|---|---|---|
| **(a) L'agent** installé sur les postes administrés | **Les trois systèmes**, en x86-64 et ARM64 | Retenu |
| **(b) Le serveur** | **Linux, en conteneur uniquement** | Retenu |
| **(c) Une application de bureau pour le technicien** | **Non.** La console est une application web (N5) | Retenu |

**Ces trois hypothèses sont à confirmer par le commanditaire** (section 15). Elles sont écrites ici pour qu'une divergence apparaisse maintenant, pas au sixième mois.

## 9.2 Le périmètre réel : cinq à six cibles, pas vingt-quatre

Un chiffre à corriger, parce qu'il a circulé : l'implémentation de référence couvre **51 architectures** (`agents/agenttypes.js`), de `Windows x86-32 console` à `Linux MIPSEL24KC (OpenWRT)` en passant par `RISC-V`, `FreeBSD x86-64`, `OpenBSD x86-64` et `Apple macOS Universal Binary`. **Ce n'est pas notre périmètre.**

Le besoin réel se réduit à :

| Cible | Priorité | Remarque |
|---|---|---|
| `x86_64-pc-windows-msvc` | **1** | Le parc. |
| `aarch64-pc-windows-msvc` | 2 | Postes Windows ARM, encore rares. |
| `x86_64-unknown-linux-gnu` | 3 | Serveurs clients. |
| `aarch64-unknown-linux-gnu` | 3 | |
| `x86_64-apple-darwin` | 4 | |
| `aarch64-apple-darwin` | 4 | Apple Silicon. |

**Soit cinq à six cibles.** C'est exactement le terrain sur lequel Rust est bon : **compilation croisée native à l'outillage, et binaire statique unique sans dépendance d'exécution.** C'est un argument réel en faveur du choix technique, et il mérite d'être dit : on installe un fichier sur le poste du client, pas un environnement d'exécution.

Une réserve honnête : la compilation croisée est native **pour le code Rust**. Dès qu'une liaison vers une bibliothèque système entre en jeu — et c'est le cas pour la capture d'écran sur les trois systèmes — elle redevient un chantier d'outillage.

## 9.3 Les coûts cachés, par plateforme

### Windows

La signature de code, traitée en section 8. Pas d'autre coût caché majeur. C'est la plateforme la mieux outillée et la mieux documentée pour ce type d'agent.

### macOS — la plateforme la plus sous-estimée

Trois coûts, dont le troisième est une **dépendance externe**, pas une tâche :

1. **Adhésion au Apple Developer Program.** Relevé sur `developer.apple.com/programs` le 26/11/2026 : « **$99 annual membership** », « Enroll as an individual or organization » — même montant pour un particulier et pour une organisation. La page affiche le symbole « $ » **sans code de devise** ; elle ne précise pas explicitement USD et n'affiche pas de prix en euros. Il existe aussi un **Apple Developer Enterprise Program à $299/year**, destiné aux organisations qui distribuent des applications en privé à leurs employés via un système interne ou une solution MDM, **avec conditions d'éligibilité**.
2. **Signature avec *hardened runtime* et notarisation Apple.** Sans notarisation, le binaire est refusé au lancement. La page de comparaison des adhésions contient bien une ligne « **Mac software notarization** », et la page du programme indique qu'on peut « distribute your Mac apps outside the Mac App Store using your Developer ID certificate and Apple's notarization process ». **Ces pages ne disent pas explicitement que la notarisation est incluse dans les 99 $.** Elle est présentée comme une fonctionnalité de l'adhésion, et elle s'utilise avec un certificat Developer ID, lui-même inaccessible sans adhésion payante. *À confirmer avant engagement.*
3. **TCC — et c'est le point structurant.** Un agent de prise en main a besoin d'**Enregistrement de l'écran**, d'**Accessibilité**, et potentiellement d'**Accès complet au disque**. **Ces autorisations ne peuvent pas être accordées silencieusement.** Il faut un **profil PPPC poussé par une solution MDM**, sinon l'utilisateur doit cliquer lui-même dans les Réglages.

> **Conséquence à écrire en toutes lettres, pas en note de bas de page : un déploiement macOS silencieux suppose un MDM déjà en place chez le client.** C'est une dépendance externe au projet. Si le client n'a pas de MDM, l'agent macOS exige une intervention manuelle sur chaque poste, et la promesse d'administration à distance s'effondre pour cette plateforme.
>
> *Les mécanismes TCC et PPPC décrits ici reposent sur la connaissance générale de la plateforme et n'ont pas été vérifiés dans la documentation Apple au cours de cette étude. À confirmer (section 15).*

### Linux

Pas de signature au sens Authenticode, mais trois coûts bien réels :

1. **Empaquetage `.deb` et `.rpm`**, plus une unité systemd. Et, si l'on publie un dépôt de paquets, sa **signature GPG** et son hébergement.
2. **Nommer les distributions et versions réellement supportées.** « Linux » n'est pas une cible. Proposition de départ, à arbitrer : Debian 12 et 13, Ubuntu LTS 24.04 et 26.04, Rocky/AlmaLinux 9. Ajout du 2026-12-01 : Fedora, ses deux versions maintenues (44 et 45 à cette date ; `docs/exploitation/agent-linux.md` § 1). Tout le reste est « non supporté », et c'est dit publiquement.
3. **Wayland.** Voir §4.5, réserve 2 : l'écosystème Rust de capture d'écran sous Wayland est immature (les crates spécifiques comptent quelques milliers de téléchargements). **X11 et Wayland sont deux chantiers distincts**, et le support Wayland doit faire l'objet d'une décision explicite plutôt que d'une promesse implicite.

## 9.4 Séquence de travail — à arbitrer par le commanditaire

**Les trois systèmes sont dans le périmètre v1** (§6.3). Ce qui suit n'est donc pas un filtre permettant d'en abandonner un, mais l'**ordre dans lequel on les traite**. La cible est d'environ 100 agents sur un parc très majoritairement Windows : les mener de front multiplierait le coût des lots 4, 8 et 9 sans rien livrer plus tôt.

**Proposition :**

| Rang | Plateforme | Jalon | Raison |
|---|---|---|---|
| 1 | **Windows** | Jalon 0, puis jalons 1 et 2 | C'est le parc. C'est aussi la plateforme la mieux outillée. |
| 2 | **Linux** | Après la v1 Windows (lot 9) | Serveurs clients. Coût modéré **hors bureau distant** ; le bureau distant Wayland est à traiter à part. |
| 3 | **macOS** | En dernier (lot 10) | Le plus cher : adhésion, notarisation, et surtout la **dépendance MDM** qui peut rendre le déploiement silencieux impossible chez certains clients. |

**Le commanditaire tranche l'ordre.** Si des postes macOS sont présents chez un client stratégique, la séquence peut changer — mais elle doit alors intégrer la question MDM **avant** de lancer le lot, pas pendant. Ce qui ne change pas : macOS étant désormais en v1, la question MDM (R4) doit être levée **avant la v1**, et non reportée avec le lot.

\newpage

# 10. Licence, conformité et modèle économique

## 10.1 Le modèle économique, qui commande le choix de licence

**Décision du commanditaire : full open source. « Logiciel libre auto-hébergé ; hébergement et prestations de support éventuels selon l'offre et la commande. »** Décision mise à jour par Killian le 19/12/2026 (canal Palmi).

- Le produit est **entièrement libre et auto-hébergeable gratuitement**, sans aucune fonction réservée.
- **Pas d'open-core. Pas de fonction payante. Pas d'édition entreprise.** (N6)
- La seule chose qui se paie est : « on vous l'héberge en SaaS ».
- L'organisation interne d'Aidalinfo est gratuite.

Ce modèle traverse tout le document : il interdit la tentation de garder une fonction pour l'offre payante, il impose que le chemin de signature A fonctionne parfaitement sans compte tiers (section 8), et il impose que l'amorçage en ligne de commande soit un lot *Must* (lot 7) — parce qu'un produit qu'on ne sait pas installer soi-même n'est pas réellement auto-hébergeable.

## 10.2 Licence de sortie recommandée : **AGPL-3.0**

**Recommandation nette, et une seule raison.** Le modèle « libre en auto-hébergé, payant si on héberge » est exactement celui que l'AGPL protège.

- Une licence **permissive** (MIT, Apache-2.0) laisserait n'importe qui prendre le produit, l'héberger en SaaS fermé, et le revendre sans rien reverser. **Cela tue le seul modèle de revenus.**
- L'**AGPL-3.0** impose que quiconque offre le logiciel comme service en réseau mette le code source correspondant, y compris ses modifications, à disposition de ses utilisateurs. Un concurrent qui voudrait en faire un SaaS devra publier ses modifications.
- L'**open-core** est exclu par décision (N6).

**Ce que l'AGPL ne fait pas**, et qu'il faut savoir avant de choisir : elle n'empêche pas un concurrent d'héberger le produit en publiant ses modifications. Elle rend le passage à l'acte coûteux et peu attractif, elle ne l'interdit pas. Un éditeur qui veut un verrou absolu doit choisir le propriétaire — ce qui contredirait O2 et O3.

**Effet secondaire à connaître :** l'AGPL dissuade certaines entreprises d'intégrer le produit dans leur propre offre. C'est ici un effet recherché, pas un inconvénient.

## 10.3 La contrainte Apache-2.0 est levée

Un point d'attention des versions antérieures de ce document devient **sans objet**. Tant qu'on dérivait du code de MeshCentral (Apache-2.0), la question de la compatibilité Apache → AGPL se posait. **Sans reprise de code (N2), elle ne se pose plus.**

Pour mémoire, et parce que la question pourrait revenir si un emprunt était un jour envisagé :

> **Vérifié le 26/11/2026** sur `https://www.gnu.org/licenses/license-list.html#apache2`, texte exact : « This is a free software license, compatible with version 3 of the GNU GPL. Please note that this license is not compatible with GPL version 2, because it has some requirements that are not in that GPL version. These include certain patent termination and indemnification provisions. »
>
> **Réserve d'honnêteté : cette page ne dit rien explicitement sur la compatibilité Apache-2.0 / AGPLv3.** L'entrée Apache ne mentionne pas l'AGPL, et l'entrée AGPLv3 ne mentionne pas Apache. L'AGPLv3 est bâtie sur la GPLv3 et son article 13 organise la combinaison avec des œuvres GPLv3, ce qui rend la conclusion raisonnable — **mais elle n'est pas établie par la source citée. À faire confirmer par un juriste si un emprunt de code Apache-2.0 devient envisagé.**

**En revanche, un point reste actif : l'emprunt de code à RustDesk (AGPL-3.0) serait licite** si l'œuvre résultante est sous AGPL-3.0, ce qui est la licence recommandée. Il **verrouille** cependant l'AGPL de façon définitive. Décision à prendre explicitement au jalon 0 (§4.4), pas par défaut.

## 10.4 Attribution et bonne foi

Même sans reprise de code, la démarche impose une discipline :

| # | Règle |
|---|---|
| L1 | Un fichier `NOTICE` cite MeshCentral et RustDesk comme implémentations de référence étudiées, avec leurs licences. C'est de la bonne foi, et c'est aussi la meilleure protection contre une accusation de copie. |
| L2 | Les notes d'étude de `docs/reference/` citent leurs sources sous la forme `fichier:ligne`. |
| L3 | Tout emprunt direct, s'il est décidé, est attribué **dans le fichier concerné** et mentionné dans `NOTICE`. |
| L4 | Le nom du produit ne reprend ni « Mesh » ni « Desk » (§5.2). |
| L5 | La communication publique dit que le produit **s'inspire** de ces projets. Elle ne dit jamais qu'il en dérive, ni qu'il en est compatible, tant que ce n'est pas vrai. |

**Point juridique à lever, hérité de l'étude amont.** Le dépôt `Ylianst/MeshAgent` **ne contient pas de fichier LICENSE** et GitHub n'y détecte aucune licence, alors que ses fichiers source portent un en-tête Apache-2.0 (« Copyright 2006 - 2022 Intel Corporation / Licensed under the Apache License, Version 2.0 », relevé sur `meshcore/agentcore.c`). L'intention est claire, l'ambiguïté formelle demeure. **Avec la décision P3, cette ambiguïté ne nous engage plus** (on n'utilise pas ce code), mais elle est consignée ici parce qu'elle illustre pourquoi la vérification de licence doit précéder toute réutilisation, et parce qu'elle redeviendrait bloquante si l'on changeait d'avis.

## 10.5 Conformité réglementaire

| # | Point | Traitement |
|---|---|---|
| R1 | **RGPD.** L'outil traite des données personnelles (sessions, journaux d'événements contenant des noms d'utilisateurs, captures d'écran). | Registre des traitements, durées de rétention configurables, contrat de sous-traitance pour l'offre SaaS. **À faire valider.** |
| R2 | **Enregistrement des sessions.** S'il est implémenté, il relève de la surveillance des salariés chez le client. | Hors v1. Si implémenté : consentement, information préalable, et mention au contrat. |
| R3 | **Hébergement de l'offre SaaS.** | Scaleway (France) pour la cohérence avec l'infrastructure existante. |
| R4 | **Export de chiffrement.** | Rust, TLS standard, pas de cryptographie propriétaire. A priori sans contrainte particulière. **À vérifier.** |

\newpage

# 11. Authentification, organisations et facturation

## 11.1 Principe : s'appuyer au maximum sur Better Auth

Décision du commanditaire : utiliser Better Auth et ses plugins plutôt que développer du sur-mesure.

| Besoin | Réponse |
|---|---|
| Authentification, sessions, MFA | **Better Auth** cœur |
| Multi-clients (cloisonnement MSP) | Plugin **`organization`** |
| Administration des comptes | Plugin **`admin`** |
| Facturation du SaaS | Plugin **`@better-auth/stripe`** |
| Confiance des services Rust | Plugin **`jwt`** (§4.6.2) |

**Versions relevées sur npm le 24/11/2026 :** `better-auth` **1.7.28**, `@better-auth/stripe` **1.7.28** (même train de version). La documentation stable épingle **`stripe@^23.0.0`** comme dépendance serveur.

## 11.2 Organisations = clients

L'organisation Better Auth est l'unité de cloisonnement du produit (§7.5). Elle est créée à chaud, elle porte ses membres, ses rôles, ses groupes de machines et son abonnement éventuel. C'est ce qui corrige le défaut structurel de l'implémentation de référence, dont les `domains` sont figés dans un fichier de configuration lu au démarrage (`meshcentral.js:1597-1605`).

## 11.3 Facturation : abonnement par organisation

Le plugin Stripe gère la création du client Stripe, la gestion des abonnements et le traitement des webhooks. L'abonnement **par organisation** est possible : il faut activer le plugin `organization` et fournir un **callback d'autorisation** ; les quantités de sièges se synchronisent quand les membres changent.

> **Contrainte de conception importante, à intégrer au modèle de facturation :** la documentation indique qu'**un seul abonnement actif ou en essai est autorisé par `referenceId`** (utilisateur ou organisation). Pas d'abonnements concurrents sur une même organisation.
>
> Conséquence : un changement d'offre est une **modification** de l'abonnement existant, pas la création d'un second. Un client qui voudrait deux offres distinctes — par exemple deux parcs facturés séparément — doit avoir **deux organisations**. À poser dès la conception du modèle de facturation plutôt qu'à découvrir en recette.

> **Décision du commanditaire (18/12/2026, issue #250) :** l'offre hébergée est en **libre-service**, « une organisation en plus sur notre SaaS », sans installation, sans formation payante et sans temps passé par client. L'abonnement se calcule **par appareil, sans minimum**. La spécification est l'[ADR 0035](adr/0035-saas-libre-service.md), **proposée** : ses points à trancher (§ 9, dont la lecture de N6 pour les limites de l'essai et la suspension pour impayé) ne s'appliquent pas tant qu'ils ne sont pas acceptés. N6, §10.1 et le lot 12 restent en vigueur.

## 11.4 Amorçage : ce qui vient de Better Auth, ce qui n'en vient pas

Voir lot 7. En résumé, pour éviter toute illusion :

| Besoin | Disponible nativement ? |
|---|---|
| Générer et appliquer le schéma | **Oui** : `npx auth@latest generate`, `migrate` |
| Vérifier la configuration et le schéma | **Oui** : `check`, `check schema` |
| Créer le premier administrateur | **Oui** : `npx auth@latest create-admin --email … --name "…" --role admin` |
| Générer un secret | **Oui** : `secret` |
| **Créer une organisation** | **Non.** Pas de commande native. |
| **Créer les organisations clientes, les rôles, les jetons d'enrôlement** | **Non.** |

**La CLI d'amorçage du produit est donc en partie une CLI maison**, bâtie sur les API serveur des plugins `organization` et `admin`.

*Point à vérifier : la CLI s'invoque `npx auth@latest`, et non `@better-auth/cli` dont le paquet npm est resté en **1.4.21**, décalé par rapport au train 1.7.x. Ce décalage est à confirmer avant d'en faire une dépendance de la procédure d'installation.*

\newpage

# 12. Intégration à l'écosystème Pulse myIT

## 12.1 Une option de déploiement, pas le socle

**Reformulation importante par rapport aux versions antérieures de ce document.** Avec un produit entièrement libre (N6) et des organisations gérées par Better Auth (section 11), **l'intégration au Hub 360 devient une option de déploiement parmi d'autres, pas le socle de l'authentification.**

**Exigence : le produit doit fonctionner seul, sans Pulse** (N7). Un produit libre dont l'installation suppose le SSO d'un éditeur tiers n'est pas réellement auto-hébergeable, et l'objectif O3 serait faux.

## 12.2 Les trois modes d'authentification

*Ces trois modes sont des **configurations** du produit, pas des lots : la décision « tous les lots en v1 » (§6.1) ne leur applique pas la même échelle.*

| Mode | Pour qui | Statut |
|---|---|---|
| **Comptes locaux Better Auth** | Tout auto-hébergeur. **Mode par défaut.** | **Indispensable** — sans lui, O3 est faux |
| **Fournisseur OIDC générique** | Clients disposant d'Entra ID, Keycloak, Authentik… | **Attendu en v1** |
| **SSO Hub 360 (OIDC)** | Déploiement interne Aidalinfo et offre SaaS | **Cible, pas acquis** — voir §12.3 |

Les trois sont des configurations du même mécanisme : Better Auth gère un fournisseur OIDC, le Hub 360 en est un cas particulier.

## 12.3 Ce qui reste à valider côté Pulse

**Prudence : ce qui suit est une cible, pas un acquis.**

- Le rattachement d'une application au Hub 360 suit une procédure interne établie (client OIDC par organisation, autorisation des organisations en CLI, configuration par le propriétaire de l'organisation, affichage éventuel en iframe). Cette procédure est documentée en interne, **mais elle n'a pas été confrontée à ce produit.**
- Une question reste ouverte : **la correspondance entre les organisations du Hub 360 et les organisations Better Auth du produit.** Ce sont deux référentiels distincts. Les faire coïncider automatiquement est un travail à part entière, qui n'est pas chiffré ici.
- Les notifications vers la cloche du Hub 360 (client M2M, `client_credentials`, scope dédié) sont **hors périmètre v1**.

## 12.4 Ce qu'on ne fait pas

| # | |
|---|---|
| — | Pas de dépendance d'exécution à Pulse Chat, au Hub 360, ni à aucun service Aidalinfo dans l'installation par défaut. |
| — | Pas de reprise du modèle d'organisations du Hub 360 comme référentiel unique. |
| — | Pas d'intégration au ticketing en v1 (N1). |

\newpage

# 13. Risques et contre-mesures

Les risques sont classés par gravité décroissante. Pour chacun : le risque, pourquoi il est réel, et une contre-mesure **actionnable**.

## R1 — Dérive de périmètre : de « un outil » vers « un RMM complet » · **Risque n°1**

**Le risque.** Le projet commence comme « quatre fonctions sur un parc Windows » et finit, dix-huit mois plus tard, comme un RMM généraliste incomplet. Le mécanisme est toujours le même : chaque fonction demandée est « petite », « logique à cet endroit », et « on y est déjà ». L'inventaire appelle la CMDB, la CMDB appelle la supervision, la supervision appelle l'alerting, l'alerting appelle le ticketing.

**Pourquoi il est réel ici.** Aidalinfo est un MSP : chaque fonction supplémentaire a une utilité métier immédiate et démontrable. Il n'y aura jamais de mauvaise raison de dire oui.

**Contre-mesures :**
1. La section 2.2 fait foi. Toute demande qui y figure est refusée par défaut.
2. Toute réouverture d'un non-objectif est une **décision écrite et datée**, prise par le commanditaire, pas un glissement en réunion.
3. **Revue de périmètre à chaque jalon** : on compare ce qui a été livré au périmètre initial, et l'écart est mesuré et consigné.
4. **Critère d'arrêt du jalon 0** (§14.2) : si le périmètre a déjà grossi au jalon 0, c'est un signal d'arrêt, pas un détail.

## R2 — Sous-estimation de P3 : trois produits au lieu d'un

**Le risque.** Écrire l'agent, le serveur et la pile de bureau distant, c'est additionner les périmètres de RustDesk et de MeshCentral. L'ordre de grandeur total du §6.3 (**57 à 113 semaines-personne**) est probablement optimiste sur le lot 4.

**Pourquoi il est réel.** La décision est prise et assumée ; le travail de ce document n'est pas de la contester mais de la chiffrer honnêtement. Or la capture d'écran, l'encodage, l'injection d'entrées et la traversée de NAT sont quatre sujets dont chacun peut occuper une personne pendant des mois.

**Contre-mesures :**
1. **Jalon 0 sans bureau distant** (§14.2). C'est la décision de trajectoire la plus importante du document : elle livre de la valeur tôt et sans s'engager sur le poste le plus cher.
2. **Le bureau distant est le jalon suivant, et il a son propre go/no-go.** Si une maquette de capture + encodage + injection sous Windows ne tient pas la latence cible en quelques semaines, on réexamine — y compris l'option d'étudier plus profondément RustDesk, voire d'y emprunter du code (§4.4).
3. Les fourchettes sont resserrées à la sortie du jalon 0, pas avant.
4. **Livrer par fonction, pas par couche.** Chaque lot apporte une fonction utilisable en production, pas une couche technique qui n'apporte rien tant que la suivante n'existe pas.

## R3 — Wayland, ou le bureau distant Linux qui n'aboutit pas

**Le risque.** Le bureau distant sous Wayland n'aboutit pas dans un délai raisonnable, et le produit se retrouve à promettre un support Linux qu'il n'assure qu'à moitié. **Avec Linux en périmètre v1, ce risque conditionne la date de la v1** : il n'est plus reportable.

**Pourquoi il est réel.** Vérifié au §4.5 : l'écosystème Rust de capture d'écran sous Wayland est immature. `xcap` annonce Wayland mais marque sa capture vidéo « WIP ». Les crates spécifiquement Wayland comptent **quelques milliers de téléchargements** (`lamco-portal` 4 978, `lamco-wayland` 1 952, `pinray` 2 212), là où les crates Windows et macOS en comptent des millions.

**Contre-mesures :**
1. **Traiter X11 et Wayland comme deux chantiers distincts**, dès le découpage.
2. **Décider publiquement** du support Wayland : supporté, partiellement supporté, ou non supporté. Ne jamais le laisser implicite.
3. **Ne pas annoncer « bureau distant Linux » tant que Wayland n'est pas tranché.** Annoncer « bureau distant Linux (X11) » est honnête ; « bureau distant Linux » ne l'est pas.

## R4 — macOS bloqué par l'absence de MDM chez le client

**Le risque.** L'agent macOS est développé, signé et notarisé, puis il s'avère indéployable silencieusement chez les clients qui n'ont pas de MDM. Le coût est engagé, la valeur ne vient pas. **Avec macOS en périmètre v1, ce risque conditionne la date de la v1** : la qualification MDM devient un préalable à la v1, pas au seul lot 10.

**Contre-mesures :**
1. **Qualifier la présence d'un MDM chez les clients concernés AVANT d'engager le lot 10.** C'est un préalable, pas une tâche du lot.
2. Prévoir et documenter le **mode dégradé** : installation assistée avec clics de l'utilisateur dans les Réglages.
3. macOS en dernier (§9.4).

## R5 — Montée en compétence Rust

**Le risque.** L'équipe maîtrise la pile TypeScript/Nuxt. Rust, et surtout le Rust système (service Windows, liaisons vers les API natives, asynchrone), est un autre métier. La courbe d'apprentissage n'est pas chiffrée dans les fourchettes du §6.3.

**Contre-mesures :**
1. **Le jalon 0 est aussi un jalon d'apprentissage.** C'est un de ses objectifs, et il faut l'assumer dans son évaluation : un jalon 0 qui prend plus de temps que prévu mais qui forme l'équipe n'est pas un échec.
2. Figer la version de Rust (`rust-toolchain.toml`) et les conventions dès le début.
3. Revue de code systématique sur le code Rust, par quelqu'un d'autre que l'auteur.
4. Envisager un accompagnement externe ponctuel sur les points durs (capture d'écran, service Windows). **Coût non chiffré ici.**

## R6 — Fuite inter-clients

**Le risque.** Un défaut de cloisonnement expose les machines d'un client à un autre. Pour un MSP dont les clients peuvent être concurrents, ce n'est pas un incident technique : c'est une rupture de contrat et un risque réputationnel majeur.

**Contre-mesures :** les exigences C1 à C5 du §7.5, et en particulier **C3 — le test automatisé d'étanchéité exécuté à chaque CI**. C'est la seule contre-mesure qui tienne dans la durée : une revue de code ne rattrape pas un gestionnaire oublié six mois plus tard.

## R7 — Offre SaaS : Aidalinfo devient l'éditeur de référence des binaires

**Le risque, qui ne s'était pas posé jusqu'ici.** En mode SaaS hébergé par Aidalinfo, si l'offre utilise le **chemin B** (§8.4), les agents déployés sur les postes des clients sont signés par le certificat d'Aidalinfo. **Aidalinfo devient l'éditeur de référence de ces binaires**, avec la responsabilité et le rayon d'impact que cela implique :

- une compromission du processus de signature ou du compte Azure permettrait de signer un binaire malveillant reconnu comme légitime **sur tous les parcs clients** ;
- une **révocation** du certificat — pour quelque raison que ce soit — invaliderait les agents déjà déployés chez **tous** les clients simultanément ;
- Aidalinfo répond d'un binaire qui tourne en `SYSTEM` chez des tiers.

**Contre-mesures proposées :**
1. **Séparer les identités de signature.** Un profil de certificat distinct pour les agents du SaaS et pour les binaires publics du projet, afin qu'une révocation n'ait pas un rayon d'impact maximal. *(Attention : la formule Essentiel d'Azure Artifact Signing n'offre qu'**un profil de chaque type** (§8.4). Séparer les identités peut donc imposer la formule Premium, à 89,76 €/mois, ou un second compte. À chiffrer avant d'arbitrer.)*
2. **Horodater systématiquement** : une signature horodatée reste valide pour les binaires déjà signés même après expiration du certificat. L'effet d'une révocation sur les binaires horodatés dépend de la date de révocation — **à vérifier précisément** avant de s'en prévaloir comme contre-mesure.
3. **Procédure de révocation écrite et répétée** : qui décide, qui exécute, comment on redéploie un parc entier, en combien de temps.
4. **Offrir le chemin A aux clients SaaS qui le préfèrent**, et le documenter comme un arbitrage souveraineté / commodité (§8.5).
5. **Le dire au contrat.** Le client doit savoir qui signe le binaire qui tourne en `SYSTEM` sur ses postes.

## R8 — Faux positifs antivirus

Traité au §7.1. **Contre-mesure : le budgéter comme une charge récurrente d'exploitation**, prévoir les exclusions de politique documentées, la procédure de soumission aux éditeurs, et informer le client avant le déploiement.

## R9 — Dépendance au dépôt de référence qui se ferme

**Le risque.** NetLock est passé en open-core en 2026 ; cela peut arriver à n'importe quel projet.

**Pourquoi il est faible ici.** C'est précisément l'intérêt de la décision P3 : on n'a **aucune dépendance de code** à MeshCentral ni à RustDesk. Si l'un des deux se ferme demain, on perd une source d'étude, pas une brique.

**Contre-mesure :** conserver une copie locale des dépôts étudiés et les notes de `docs/reference/`, qui restent valables indépendamment de ce que fait l'amont.

## R10 — La CI devient inutilisable

**Le risque.** Compiler du Rust pour six cibles plus le TypeScript produit une CI longue, que l'équipe contourne, et le projet perd son filet — c'est-à-dire exactement le défaut qu'on reproche à l'implémentation de référence (§4.3 mécanisme 14).

**Contre-mesures :** déclenchement par chemin, caches séparés, **mesure du temps de compilation dès le jalon 0** (critère 8), et seuil d'alerte explicite : au-delà d'environ 20 minutes pour une CI complète, on optimise avant d'ajouter.

## R11 — Verrouillage et dérive de la liste d'IP

**Le risque.** Deux formes, et la seconde est la plus probable. **Verrouillage** : une liste erronée ferme la console à tout le monde, y compris à ceux qui pourraient la corriger. **Dérive** : l'IP d'un technicien en télétravail change, l'incident se répète, et au troisième quelqu'un ajoute `0.0.0.0/0` « temporairement ». L'exigence S14 devient alors décorative tout en restant affichée comme active — c'est le pire des deux mondes, parce qu'on croit être protégé.

**Contre-mesures :**
1. **Chemin de reprise par construction** (E8) : la CLI du lot 7 s'exécute sur le serveur et ne passe pas par la liste. Procédure écrite, et **jouée** à chaque jalon.
2. **Lister une sortie stable plutôt que des IP personnelles** : l'IP de sortie d'un VPN ou d'un réseau maillé (WireGuard, Tailscale, le bastion existant). Une entrée stable au lieu d'une liste éditée chaque semaine. **À arbitrer** (§15.1).
3. Si des IP individuelles sont malgré tout retenues : **durée de validité par entrée** et revue périodique, sans quoi la liste ne fait que grossir.
4. **Toute modification de liste est auditée** (S8) : qui, quand, quelle entrée. Un `0.0.0.0/0` doit laisser une trace nominative.

\newpage

# 14. Trajectoire par jalons

## 14.1 Principe

Les jalons livrent **par fonction**, pas par couche. Chaque jalon produit quelque chose d'utilisable, et chacun porte un **go/no-go explicite**. Les durées sont des ordres de grandeur non engageants, dérivés du §6.3.

## 14.2 Jalon 0 — Preuve de concept · **le plus important**

**Objet.** Lot 0. Un agent Windows en Rust qui s'enregistre, remonte son inventaire, exécute du PowerShell et lit les journaux d'événements. **Sans bureau distant**, délibérément.

**Pourquoi sans bureau distant.** C'est le lot le plus cher et le plus incertain (§6.3 : 10 à 20 semaines-personne). Le reporter permet de valider le socle — protocole, identité, service `SYSTEM`, chaîne de compilation, couture Better Auth — avant de s'engager dessus. Et il permet de livrer de la valeur tôt : un agent qui exécute du PowerShell et lit les journaux d'événements sur 100 postes est **déjà utile** à l'infogérance.

**Durée indicative : 4 à 8 semaines-personne.**

**Décisions à produire pendant ce jalon** (elles conditionnent la suite) :

| # | Décision |
|---|---|
| D1 | `EvtQuery` via le crate `windows`, ou WMI ? (§4.5, réserve 1) |
| D2 | Jeton Better Auth : JWT vérifiable localement, ou opaque ? (§4.6.2) |
| D3 | `sqlx` ou `SeaORM` ? (§4.5) |
| D4 | Base unique avec filtrage, ou schéma par organisation ? (§7.5) |
| D5 | Gestionnaire de paquets Windows : winget, Chocolatey, ou les deux ? (lot 5) |
| D6 | Emprunt de code à RustDesk : oui ou non, et avec quelles conséquences sur la licence ? (§4.4, §10.3) |
| D7 | Contribution en amont : oui ou non ? (sans objet pour le code, mais la question se pose pour les signalements de bugs) |
| D8 | Nom du produit : recherche d'antériorité lancée (§5.3) |

**Critère go/no-go — énoncé pour pouvoir dire non :**

> **GO si, et seulement si** : les 8 critères d'acceptation du lot 0 sont satisfaits ; les décisions D1 à D5 sont prises et écrites ; les fourchettes de charge des lots 1 à 5 sont resserrées à un facteur inférieur à 1,5 ; le temps de compilation complète en CI est mesuré et inférieur au seuil ; **et le périmètre n'a pas grossi** depuis la section 2.
>
> **NO-GO si** : le lot 0 dépasse significativement son ordre de grandeur sans explication de montée en compétence ; ou si une décision structurante (D1, D2) reste ouverte ; ou si le périmètre a déjà dérivé.
>
> **En cas de NO-GO, l'option de repli est écrite d'avance** : reprendre l'examen des positions hybrides écartées en §4.1, ou réévaluer la pertinence du projet au regard du coût d'un contournement commercial (négocier une licence avec AmidaWare, par exemple). **Un NO-GO n'est pas un échec : c'est la raison d'être d'un jalon 0.**

## 14.3 Jalon 1 — Socle utilisable en production interne

**Contenu :** lots 1, 2, 3 et 7. Socle serveur et console, commandes et terminal, journaux d'événements, amorçage CLI. *(Le lot 8, signature de code, est reporté à une livraison séparée.)*

**Livrable :** le produit est déployé sur **le parc interne d'Aidalinfo** et utilisé quotidiennement. Trois des quatre fonctions socle sont couvertes.

**Durée indicative : 16 à 32 semaines-personne.**

**Go/no-go :** le produit est utilisé réellement par les techniciens pendant **au moins 4 semaines** sans retour au produit précédent pour les fonctions couvertes. C'est le seul critère qui compte : un outil qu'on contourne n'est pas adopté.

## 14.4 Jalon 2 — Bureau distant Windows

**Contenu :** lot 4. Le jalon le plus coûteux, isolé exprès pour porter son propre go/no-go.

**Durée indicative : 10 à 20 semaines-personne.**

**Go/no-go intermédiaire, à poser tôt :** une **maquette** capture + encodage + injection sous Windows atteint la latence cible (< 200 ms en réseau local) en quelques semaines. Sinon, on réexamine — y compris l'emprunt de code à RustDesk (D6), qui doit rester une option vivante jusqu'ici.

## 14.5 Jalon 3 — Paquets et correctifs

**Contenu :** lots 5 et 6. La quatrième fonction socle, plus le transfert de fichiers.

**Durée indicative : 10 à 20 semaines-personne.**

**Livrable :** les quatre fonctions socle sont couvertes sur Windows. **C'est la version 1.0, et c'est le moment de la publication publique du dépôt** (si elle n'a pas eu lieu avant — voir ci-dessous).

## 14.6 Jalon 4 — Ouverture et offre SaaS

**Contenu :** lots 11 et 12. Observabilité, exploitation, facturation.

**Durée indicative : 5 à 9 semaines-personne.**

**Question de trajectoire à trancher : quand ouvre-t-on le dépôt ?**

| Option | Pour | Contre |
|---|---|---|
| **Dès le jalon 0** | Cohérent avec O2 ; construit la crédibilité tôt ; les retours arrivent plus tôt | On expose un produit immature ; on s'expose à la critique et à une charge de gestion de communauté avant d'avoir les moyens d'y répondre |
| **Au jalon 3 (v1.0)** | On ouvre un produit qui fonctionne | On ouvre tard ; la démarche peut sembler opportuniste |

**Recommandation : ouvrir au jalon 1**, quand le produit est utilisé en interne et qu'il fait quelque chose d'utile, avec un avertissement clair sur la maturité. C'est le compromis entre crédibilité et charge. **À arbitrer.**

## 14.7 Jalons ultérieurs — **en périmètre v1**

Ces deux jalons ne sont plus optionnels : ils font partie de la v1 (§6.3). Ils restent en fin de séquence parce que c'est l'ordre de travail le plus économique, pas parce qu'on pourrait s'en passer.

| Jalon | Contenu | Durée indicative |
|---|---|---|
| 5 | Agent Linux (lot 9) — **avec décision Wayland explicite** (R3, bloquant pour la v1) | 6 à 12 sem.-pers. |
| 6 | Agent macOS (lot 10) — **la levée de R4 est un préalable à la v1** | 6 à 12 sem.-pers. |

## 14.8 Vue d'ensemble

| Jalon | Contenu | Durée indicative | Cumul |
|---|---|---|---|
| **0** | Preuve de concept Windows, **sans bureau distant** | 4 – 8 | 4 – 8 |
| **1** | Socle utilisable en interne (3 fonctions sur 4) | 16 – 32 | 20 – 40 |
| **2** | Bureau distant Windows | 10 – 20 | 30 – 60 |
| **3** | Paquets et correctifs — **v1.0** | 10 – 20 | 40 – 80 |
| **4** | Observabilité et offre SaaS | 5 – 9 | 45 – 89 |
| **5** | Agent Linux | 6 – 12 | 51 – 101 |
| **6** | Agent macOS | 6 – 12 | **57 – 113** |

**Rappel, pour qu'il n'y ait aucune ambiguïté : ces chiffres sont des ordres de grandeur non engageants**, en semaines-personne, hors montée en compétence Rust (R5). Leur raison d'être est de situer l'échelle du projet et de permettre une décision éclairée — pas de planifier. **Le jalon 0 existe pour les resserrer.**

\newpage

# 15. Points à confirmer avant engagement

Tout ce qui, dans ce document, repose sur une hypothèse, une source non consultée de première main, ou une information contradictoire. **Aucun engagement ne devrait être pris sans avoir traité les points marqués « bloquant ».**

## 15.1 Décisions qui appartiennent au commanditaire

| # | Point | Section |
|---|---|---|
| 1 | **Le découpage (a) agent sur 3 OS / (b) serveur Linux conteneurisé / (c) pas d'application de bureau** est une hypothèse de travail, à confirmer. | §9.1 |
| 2 | La **séquence Windows → Linux → macOS** est une proposition, à arbitrer. | §9.4 |
| 3 | Le **nom du produit** n'est pas arrêté ; aucune des 5 pistes n'a fait l'objet d'une recherche d'antériorité. | §5.3 |
| 4 | **Quand ouvrir le dépôt public ?** (recommandation : jalon 1) | §14.6 |
| 5 | **Emprunter du code à RustDesk ?** Licite sous AGPL, mais verrouille l'AGPL définitivement. | §4.4, §10.3 |
| 6 | **RPO 24 h / RTO 4 h** sont des hypothèses de départ. | §7.4 |
| 7 | Distributions Linux **nommément supportées** : la liste proposée est à arbitrer. | §9.3 |
| 8 | **Listes d'IP : sortie de VPN ou IP individuelles ?** Lister l'IP de sortie d'un VPN ou d'un réseau maillé est la version robuste ; des IP personnelles imposent une durée de validité par entrée et une revue périodique. | §7.6, R11 |

## 15.2 Points techniques — **bloquants pour le jalon 0**

| # | Point | Pourquoi c'est bloquant | Comment trancher |
|---|---|---|---|
| 9 | **`EvtQuery` / `EvtNext` / `EvtRender` dans le crate `windows`.** La feature `Win32_System_EventLog` existe bien en 0.62.2 (vérifié sur docs.rs). **La présence des fonctions n'a pas pu être confirmée** : la page du module renvoie 404. | Conditionne la conception du lot 3. | Test de compilation d'une dizaine de lignes avec `features = ["Win32_System_EventLog"]`, ou consultation de `microsoft.github.io/windows-docs-rs`. Repli identifié : WMI (`Win32_NTLogEvent`). |
| 10 | **Jeton Better Auth : JWT ou opaque ?** La documentation indique que les jetons ne sont des JWT que dans certaines conditions ; sinon ils sont opaques. **Les conditions exactes n'ont pas été vérifiées.** | Si le jeton est opaque, la vérification locale par les services Rust est impossible et toute l'architecture de la couture change. | Test réel avec `better-auth` 1.7.28 et le plugin `jwt` : obtenir un jeton sur `/api/auth/token`, vérifier sa forme, et le valider contre `/api/auth/jwks` depuis un programme Rust. |
| 11 | **Maturité de `xcap` pour la capture vidéo continue.** La description annonce « video recording (WIP) ». | Conditionne le choix de la brique de capture sur les trois systèmes. | Maquette de capture continue à 30 images/s sur chaque plateforme cible. |

## 15.3 Points techniques — à confirmer avant les lots concernés

| # | Point | Section |
|---|---|---|
| 12 | **Nom exact du type de magasin `jsign`** pour Azure Artifact Signing. **Non vérifié. Ne pas l'inventer** : relever dans la documentation de `jsign`. | §8.4 |
| 13 | **Éligibilité à Azure Artifact Signing** : UE/US/CA/UK avec historique vérifiable d'au moins 3 ans. **Les sources divergent sur la liste des pays.** À confirmer sur la documentation Microsoft. | §8.4 |
| 14 | **Effet d'une révocation de certificat sur les binaires déjà signés et horodatés.** Invoqué comme contre-mesure au risque R7 : à vérifier avant de s'en prévaloir. | §13 (R7) |
| 15 | **Coût réel de la séparation des identités de signature** (SaaS vs public) : la formule Essentiel n'offre qu'un profil de chaque type. Formule Premium ou second compte ? | §13 (R7) |
| 16 | **TCC et PPPC sous macOS** : les mécanismes décrits reposent sur la connaissance générale de la plateforme, **non vérifiée dans la documentation Apple** au cours de cette étude. | §9.3 |
| 17 | **Inclusion de la notarisation dans l'adhésion à 99 $.** Les pages Apple lues ne le disent **pas explicitement** ; elles la présentent comme une fonctionnalité de l'adhésion. La devise n'est pas précisée sur la page (symbole « $ » sans code). | §9.3 |
| 18 | **Présence d'un MDM chez les clients ayant des postes macOS.** Préalable à la v1 (R4), pas une tâche du lot 10. | §13 (R4) |
| 19 | **Décalage de version de `@better-auth/cli`** (1.4.21 contre le train 1.7.x) et invocation par `npx auth@latest`. À confirmer avant d'en faire une dépendance d'installation. | §11.4 |
| 20 | **Disponibilité des modules natifs côté agent** : les relevés de `agents/modules_meshcore/` décrivent l'implémentation de référence, pas nécessairement ce qui sera nécessaire côté Rust. Mention pour mémoire. | §4.3 |
| 21 | **Compatibilité Apache-2.0 → AGPL-3.0** : la page FSF confirme Apache-2.0 / GPLv3, **mais ne dit rien sur l'AGPLv3**. Sans objet avec la décision « tout en Rust » ; redeviendrait bloquant en cas d'emprunt de code Apache-2.0. | §10.3 |
| 22 | **Conformité RGPD** du traitement (sessions, journaux, captures) : à faire valider. | §10.5 |
| 23 | **Correspondance entre les organisations du Hub 360 et celles de Better Auth** : travail à part entière, non chiffré. | §12.3 |

## 15.4 Chiffres repris d'études antérieures, non revérifiés ici

| # | Chiffre | Origine |
|---|---|---|
| 24 | Licence Tactical RMM, tarifs sponsors (55 $/mois, 600 $/an), mécanisme de signature par jeton | Étude préparatoire du 26/11/2026, non revérifiée dans ce document |
| 25 | Bascule open-core de NetLock RMM en 2026 et suspension des commits publics | idem |
| 26 | Tarifs Azure Artifact Signing (8,97 €/mois, 89,76 €/mois, 0,0045 €/signature) | Relevé via l'API de tarification Azure le 26/11/2026 |
| 27 | Exigence CA/Browser Forum de juin 2023 (clé privée en matériel certifié, OV et EV) | Étude préparatoire |
| 28 | Popularité des projets (MeshCentral ~7 760 ★, RustDesk 131 639 ★, rustdesk-server 10 826 ★, MeshAgent ~414 ★) | Relevés du 26/11/2026 |
| 29 | Absence de fichier LICENSE sur `Ylianst/MeshAgent`, en-têtes Apache-2.0 dans les sources | Relevé du 26/11/2026 |
| 30 | Versions `better-auth` / `@better-auth/stripe` 1.7.28 (24/11/2026), `stripe@^23.0.0` | Registre npm, 26/11/2026 |

\newpage

# Annexe A — Méthode d'analyse

## A.1 Objet analysé

Dépôt **MeshCentral**, cloné en superficiel le 26/11/2026.

- Branche : `master`
- Commit : `bf9af130ba42dad7afb416f9f1551cef074b9e6b`
- Message : « improve Clipboard in modern ui (#8405) »
- Date : jeudi 26 novembre 2026, 16:09:57 +0100
- Version déclarée : MeshCentral 1.3.2 (`package.json`)

## A.2 Commandes utilisées

Les chiffres cités dans ce document sont reproductibles avec les commandes suivantes, exécutées à la racine du dépôt cloné.

```sh
# Volumétrie du code serveur
wc -l *.js | sort -rn

# Volumétrie de l'interface
wc -l views/*.handlebars

# Cœur agent et ses modules
wc -l agents/meshcore.js
ls agents/modules_meshcore/ | wc -l

# Modules natifs requis par le cœur agent
grep -o "require('win-[a-z-]*')\|require('child_process')\|require('service-manager')" \
  agents/meshcore.js | sort | uniq -c | sort -rn

# Style du code
grep -o '\bvar\b'  meshuser.js | wc -l
grep -o '\bconst\b' meshuser.js | wc -l
grep -o '\blet\b'  meshuser.js | wc -l
grep -h -o 'catch (ex) { }' *.js | wc -l   # 664
grep -h -o 'catch'          *.js | wc -l   # 1321

# Tests et intégration continue
find . -path ./.git -prune -o -name '*test*' -print
ls .github/workflows/

# Moteurs de base de données supportés
sed -n '38,39p' db.js

# Cibles d'architecture de l'agent
grep -c "desc:" agenttypes.js              # 51

# Point d'accroche de signature externe
grep -ci "externalsignjob" meshcentral-config-schema.json   # 0
```

## A.3 Sources externes consultées le 26/11/2026

| Source | Objet | Résultat |
|---|---|---|
| `gnu.org/licenses/license-list.html#apache2` | Compatibilité Apache-2.0 / GPL | Compatible GPLv3, **pas** GPLv2. **Rien sur l'AGPLv3.** |
| `developer.apple.com/programs/` | Tarif Apple Developer Program | « $99 annual membership » ; Enterprise « $299/year » |
| `developer.apple.com/support/compare-memberships/` | Notarisation | Ligne « Mac software notarization » présente ; inclusion non explicite |
| `docs.rs/crate/windows/latest/features` | Feature `Win32_System_EventLog` | **Présente** en 0.62.2 |
| `docs.rs/windows/latest/windows/Win32/System/EventLog/` | Fonctions `Evt*` | **HTTP 404 — non vérifiable** |
| `crates.io/api/v1/crates/{xcap,scap,windows-capture}` | Versions et téléchargements | Voir §4.5 |

## A.4 Ce que cette analyse ne couvre pas

- **Le dépôt `Ylianst/MeshAgent`** (code C de l'agent) n'a pas été cloné ni analysé. Les affirmations le concernant proviennent de relevés d'étude préparatoire et sont signalées comme telles.
- **Le dépôt RustDesk** n'a pas été cloné ni analysé dans cette étude. Les mécanismes listés au §4.4 sont des **sujets d'étude à mener**, pas des constats.
- **Aucun test d'exécution** n'a été réalisé : ni MeshCentral installé, ni agent déployé, ni mesure de latence. Tout ce qui est dit du comportement provient de la lecture du code.
- **Les tarifs Azure** n'ont pas été revérifiés dans ce document ; ils proviennent de l'étude préparatoire du même jour.

\newpage

# Annexe B — Journal des modifications

## 1er décembre 2026 — N8 rouvert pour Android

**Agent Android (lot 13)**, par décision du commanditaire (ADR 0020, option B) : assistance accompagnée, distribution par APK servi par le serveur du produit, mises à jour poussées par la console. N8 ne vise plus que iOS. Le lot 13 est une livraison séparée, après le lot 10, et sort des totaux comme le lot 8.

## v0.3 — 26 novembre 2026

**Annexe C — schémas de communication.** Sept schémas qui fixent ce que le produit doit faire : les deux plans et les deux écouteurs, l'enrôlement et la poignée de main, les deux jambes du relais, la couture Better Auth ↔ Rust, l'auto-mise à jour avec retour arrière, les deux modes d'exécution de commande, et le chemin d'une requête à travers le cloisonnement.

**Lot 8 (signature de code) reporté à une livraison séparée**, par décision du commanditaire. Les agents restent non signés ; la chaîne de production porte une étape de signature configurable et désactivée. Les sections 8 et lot 8 restent en place comme spécification de la livraison à venir, et sortent des totaux.

| | v0.2 | **v0.3** |
|---|---|---|
| Périmètre engagé | 60 – 119 | **57 – 113** |
| Jalon 1 | 19 – 38 | 16 – 32 |
| Lot 8 | *Must* | *livraison séparée* |

## v0.2 — 26 novembre 2026

Trois décisions du commanditaire, prises après la rédaction de la v0.1, ont été **repliées dans le corps du document** plutôt qu'ajoutées en annexe. Le document est de nouveau cohérent de bout en bout ; cette annexe dit ce qui a bougé, pour qui a lu la v0.1.

### 1. Tous les lots passent en périmètre v1

Il n'y a plus de *Should* ni de *Could*. Les lots 6, 9, 10, 11 et 12 deviennent *Must*.

| Section | Ce qui a changé |
|---|---|
| §2.2, N10 | N'est plus une exclusion mais un **ordre de travail** : les trois systèmes sont en v1 |
| §6.1 | La méthode ne conserve que *Must* / *Won't* |
| §6.2 | Lots 6, 9, 10, 11, 12 : priorité passée à *Must* |
| §6.3 | Le total engagé est l'intégralité ; le sous-total Windows reste affiché **pour mémoire**, il n'est plus un point d'arrêt |
| §9.4 | « Priorisation » devient « séquence de travail » : on choisit l'ordre, plus le périmètre |
| §13, R3 et R4 | Wayland et la dépendance MDM macOS **conditionnent désormais la date de la v1** |
| §14.7 | Les jalons 5 et 6 ne sont plus optionnels |

### 2. Filtrage par IP source du plan opérateur

| Section | Ce qui a été ajouté |
|---|---|
| **§7.6** (nouvelle) | Exposition réseau : plan agent ouvert / plan opérateur restreint, découpage **par qui se connecte**, deux écouteurs plutôt qu'un filtre de chemin, et la jambe spectateur du relais du côté opérateur |
| **S14** | Restriction par IP source, listes par organisation, double application, saut de proxy de confiance |
| **E8** | Procédure de reprise en cas de verrouillage, par la CLI du lot 7 |
| **R11** | Verrouillage et dérive de la liste — le `0.0.0.0/0` « temporaire » |
| Lot 1, lot 4 | Gestion des listes et restriction de la jambe spectateur ; charge du lot 1 portée de 6-12 à 7-14 |
| §15.1, point 8 | Sortie de VPN ou IP individuelles : à arbitrer |

### 3. Maquette d'interface

La maquette (`maquette/Modernisation-MeshCentral.zip`, export Claude Design du 26/11/2026) **fait foi pour la conception de la console** (lot 1), sous réserve de vérifier son adhérence aux lots 2 à 5.

### Effet cumulé sur les ordres de grandeur

| | v0.1 | **v0.2** |
|---|---|---|
| Périmètre engagé | *Must* Windows : 40 – 80 | **Tous lots : 60 – 119** |
| Lot 1 | 6 – 12 | 7 – 14 |
| Exigences de sécurité | S1 – S13 | S1 – **S14** |
| Exigences d'exploitabilité | E1 – E7 | E1 – **E8** |
| Risques | R1 – R10 | R1 – **R11** |
| Points à confirmer | 29 | 30 |

**Ce qui n'a pas changé, et c'est volontaire :** le jalon 0 reste sans bureau distant, et son go/no-go garde tout son sens. Un périmètre v1 plus large rend la preuve de concept plus nécessaire, pas moins.

## v0.1 — 26 novembre 2026

Version initiale.

\newpage

# Annexe C — Schémas de communication

Ces schémas ne décrivent pas une implémentation existante : ils fixent **ce que le produit doit faire**, et servent de référence commune aux lots 0 à 4. Chacun dit aussi ce qu'il ne montre pas, parce qu'un schéma qui laisse croire qu'il est complet est pire qu'une absence de schéma.

## C.1 Vue d'ensemble : deux plans, deux écouteurs

Le découpage se fait par **qui se connecte** (§7.6), pas par ce que fait le point d'entrée.

```
  RÉSEAU CLIENT                            SERVEUR

  ┌──────────────────┐              ╔══════════════════════╗
  │ Poste administré │              ║ agents.<domaine>     ║
  │  ┌────────────┐  │  TLS 1.3     ║ OUVERT à toute IP    ║
  │  │ agent      │──┼─────────────▶║  ┌────────────────┐  ║
  │  │ (SYSTEM)   │  │  WebSocket   ║  │ server-gateway │  ║
  │  │ 0 port     │  │  sortante    ║  └───────┬────────┘  ║
  │  │ entrant    │  │              ║          │           ║
  │  └────────────┘  │              ║  ┌───────▼────────┐  ║
  └──────────────────┘              ║  │ server-relay   │  ║
                                    ║  └───────┬────────┘  ║
  ┌──────────────────┐              ╠══════════╪═══════════╣
  │ Poste technicien │              ║ console.<domaine>    ║
  │  ┌────────────┐  │  TLS 1.3     ║ RESTREINT  (S14)     ║
  │  │ navigateur │──┼─────────────▶║  ┌───────▼────────┐  ║
  │  └────────────┘  │              ║  │ console Nuxt   │  ║
  │  IP listée       │              ║  │ + server-api   │  ║
  └──────────────────┘              ║  └───────┬────────┘  ║
                                    ║      PostgreSQL      ║
                                    ╚══════════════════════╝
```

**Ce que le schéma montre.** Les deux flèches partent du réseau du client : aucune connexion n'entre jamais chez lui. Les deux écouteurs sont **distincts** — l'écouteur console n'expose aucun point d'entrée agent, même non filtré, parce qu'un filtrage par préfixe de chemin échoue en s'ouvrant.

**Ce qu'il ne montre pas.** Le proxy inverse, qui applique le premier des deux filtrages de S14. Le poinçonnage pair-à-pair éventuel (§4.4) : le relais serveur reste le chemin garanti.

## C.2 Enrôlement et poignée de main de l'agent

Reprend les propriétés du mécanisme 1 du §4.3, sans en copier le protocole.

```
  agent                                            server-gateway
    │                                                     │
    │ 1. ouverture TLS 1.3                                │
    │────────────────────────────────────────────────────▶│
    │                                                     │
    │ 2. empreinte du certificat serveur VU + nonce A     │
    │────────────────────────────────────────────────────▶│
    │                                                     │
    │ 3. même empreinte + nonce S                         │
    │◀────────────────────────────────────────────────────│
    │      ├─ si l'empreinte diffère : l'agent COUPE      │
    │      └─ (épinglage : un proxy TLS fait échouer)     │
    │                                                     │
    │ 4. certificat agent + signature(hash‖nonceA‖nonceS) │
    │────────────────────────────────────────────────────▶│
    │ 5. certificat serveur + signature                   │
    │◀────────────────────────────────────────────────────│
    │                                                     │
    │ 6. jeton de groupe (1er démarrage seulement)        │
    │────────────────────────────────────────────────────▶│
    │                                  ├─ durée limitée   │
    │                                  ├─ usages limités  │
    │                                  └─ révocable       │
    │                                                     │
    │ 7. identité = empreinte de la clé publique agent    │
    │◀───────────────── session établie ─────────────────▶│
```

**Le point à retenir.** La clé privée est générée sur le poste et ne le quitte jamais (S4). L'identité du poste **dérive** de sa clé publique : il n'y a aucun secret partagé à distribuer, donc rien à voler côté serveur qui permettrait d'usurper un agent.

**Ce qu'il ne montre pas.** L'anti-rejeu, le détail des champs annoncés (version, plateforme, capacités), et la reprise après coupure — l'agent rejoue cette séquence à chaque reconnexion.

## C.3 Session de bureau distant : les deux jambes du relais

**C'est le schéma le plus important de cette annexe**, parce qu'il montre le trou que l'exigence S14 ferme.

```
                        ┌──────────────────┐
                        │  server-relay    │
                        │                  │
   jambe AGENT          │  appaire les     │          jambe SPECTATEUR
   ouverte à toute IP   │  deux extrémités │   restreinte par IP (S14)
         │              │                  │                │
         ▼              │  canal multiplexé│                ▼
  ┌─────────────┐       │  protocole       │       ┌─────────────────┐
  │ agent       │──────▶│  numéroté et     │◀──────│ navigateur du   │
  │ (SYSTEM)    │       │  versionné       │       │ technicien      │
  └─────────────┘       └──────────────────┘       └─────────────────┘
   capture écran                                     affichage
   injection entrées                                 clavier / souris

   ⚠ Les DEUX jambes aboutissent au relais.
     Raisonner « l'interface est restreinte, le reste est ouvert »
     laisse la jambe spectateur ouverte — soit un canal authentifié
     mais non restreint vers le bureau d'un poste client.
     La jambe spectateur appartient au PLAN OPÉRATEUR.
```

**Multiplexage.** Plusieurs spectateurs sur une même session ne doivent pas multiplier la charge d'encodage côté agent (§4.3, mécanisme 5). À prévoir dès la conception du flux vidéo : le rattraper après coup impose de refaire la chaîne d'encodage.

**Ce qu'il ne montre pas.** Le codec et l'adaptation au débit, le consentement utilisateur (S9), et le cas limite qui distingue un outil utilisable d'une démonstration : l'injection sur l'invite UAC et sur le bureau de connexion.

## C.4 Couture Better Auth ↔ services Rust

Les services Rust doivent faire confiance aux sessions émises par Nitro **sans interroger la base ni rappeler Nitro à chaque requête** (§4.6.2).

```
  navigateur        console Nuxt / Nitro         service Rust
      │              (Better Auth)                    │
      │                     │                         │
      │ 1. connexion        │                         │
      │────────────────────▶│                         │
      │                     │                         │
      │ 2. session          │                         │
      │◀────────────────────│                         │
      │                     │                         │
      │ 3. GET /api/auth/token                        │
      │────────────────────▶│                         │
      │◀──── jeton ─────────│                         │
      │                     │                         │
      │ 4. requête + jeton                            │
      │──────────────────────────────────────────────▶│
      │                     │                         │
      │                     │ 5. GET /api/auth/jwks   │
      │                     │◀────────────────────────│
      │                     │─── clé publique ───────▶│
      │                     │    (mise en cache)      │
      │                     │                         │
      │                     │   6. vérification LOCALE
      │                     │      de la signature
      │                     │   7. autorisation fine :
      │                     │      le service Rust décide
      │                     │      seul des droits sur
      │                     │      un groupe de machines
      │◀──────────────────────────── réponse ─────────│
```

> **Point bloquant pour le jalon 0 (D2, §15.2).** La documentation de Better Auth indique que **les jetons ne sont des JWT que dans certaines conditions ; sinon ils sont opaques**. Si le jeton est opaque, l'étape 6 est impossible et il faut rappeler Nitro à chaque requête. **Ce schéma décrit la route souhaitée, pas une route vérifiée** : à trancher par un test réel avant d'écrire le code qui en dépend.

## C.5 Auto-mise à jour d'un agent, avec retour arrière

Un agent qui ne sait pas revenir en arrière est une panne de parc en puissance.

```
  serveur                                  agent
     │                                       │
     │ 1. nouvelle version disponible        │
     │──────────────────────────────────────▶│
     │                                       │
     │ 2. binaire envoyé par blocs           │
     │──────────────────────────────────────▶│
     │                                       │
     │ 3. empreinte attendue                 │
     │──────────────────────────────────────▶│
     │                                       │
     │                    4. vérifie empreinte ET signature
     │                       ├─ échec ──▶ REFUS, on garde l'ancien
     │                       └─ succès ─▶ suite
     │                                       │
     │                    5. bascule ATOMIQUE
     │                                       │
     │                    6. redémarrage du service
     │                                       │
     │ 7. l'agent se reconnecte              │
     │◀──────────────────────────────────────│
     │                                       │
     │    ⏱ pas de reconnexion dans le délai ?
     │       └──▶ RETOUR ARRIÈRE automatique sur l'ancien binaire
     │                                       │
```

**Dans cette livraison, les binaires ne sont pas signés** (lot 8 reporté) : l'étape 4 se limite à la vérification d'empreinte. Le point d'accroche de signature est prévu et désactivé, pour que la livraison suivante s'y branche sans refonte.

## C.6 Exécution d'une commande : deux modes distincts

La distinction vient de l'implémentation de référence (§4.3, mécanisme 6) et doit exister dès le départ.

```
  MODE A — tâche ponctuelle          MODE B — terminal interactif
  (lot 2, exécution de masse)        (lot 2, dépannage)

  console                            console
     │                                  │
     │ ordre + contexte                 │ ouverture de canal
     │ (SYSTEM ou utilisateur)          │ (relais, protocole dédié)
     ▼                                  ▼
  ┌─────────┐                       ┌─────────┐
  │ agent   │                       │ agent   │
  │ exécute │                       │ PTY     │◀──── frappe ────┐
  └────┬────┘                       └────┬────┘                 │
       │                                 │                      │
       │ sortie + code de retour         │ flux ─────────────▶──┘
       │ + durée + horodatage            │
       ▼                                 ▼
  journal d'audit                   journal d'audit
  (qui, quoi, où, quand)            (session, durée)
```

**Ce que les deux partagent.** Le contexte d'exécution — `SYSTEM` ou utilisateur connecté — est **explicite dans l'ordre, jamais implicite**, et il est affiché et journalisé. Une commande lancée sur une machine hors ligne est signalée comme telle, et non mise en file silencieusement.

## C.7 Cloisonnement : le chemin d'une requête

Une fuite inter-clients n'est pas un incident technique, c'est une rupture de contrat (§7.5).

```
  requête
     │
     ▼
  ┌────────────────────────────────┐
  │ proxy inverse                  │  filtrage IP, 1re application
  │ + saut de proxy de confiance   │  (X-Forwarded-For NON fiable
  └───────────────┬────────────────┘   s'il vient d'ailleurs)
                  ▼
  ┌────────────────────────────────┐
  │ service Rust                   │  filtrage IP, 2e application
  │                                │  lit l'IP SEULEMENT à travers
  └───────────────┬────────────────┘  le saut déclaré de confiance
                  ▼
  ┌────────────────────────────────┐
  │ authentification (jeton)       │  identité + organisation active
  └───────────────┬────────────────┘
                  ▼
  ┌────────────────────────────────┐
  │ autorisation                   │  un POINT DE DÉCISION UNIQUE
  │                                │  par capacité et par protocole
  └───────────────┬────────────────┘
                  ▼
  ┌────────────────────────────────┐
  │ couche d'accès aux données     │  l'organisation est OBLIGATOIRE
  │                                │  une requête sans organisation
  └───────────────┬────────────────┘  ne compile pas, ou échoue
                  ▼
             PostgreSQL
```

**Pourquoi le filtrage est appliqué deux fois.** Au proxy, c'est la première barrière. Dans l'application, c'est la garantie qu'un changement de topologie réseau ne la désactive pas en silence — et c'est là que l'en-tête `X-Forwarded-For` doit n'être lu qu'à travers un saut explicitement déclaré de confiance, faute de quoi la liste d'IP devient une formalité qu'il suffit de déclarer soi-même.

**Le test qui compte** : C3, exécuté à chaque CI — un utilisateur de l'organisation A tente d'accéder à chaque type de ressource de l'organisation B, par identifiant direct, et toutes les tentatives échouent. Une revue de code ne rattrape pas un gestionnaire oublié six mois plus tard.

---

*Fin du document. Version 0.3 — brouillon pour relecture. Killian Stein, Aidalinfo / Pulse myIT, 26 novembre 2026.*
