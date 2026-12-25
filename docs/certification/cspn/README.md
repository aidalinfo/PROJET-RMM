# Préparation d'une évaluation CSPN — PROJET-RMM

**État au 4 décembre 2026 : dossier préparatoire de l'éditeur, révision 0.1.** Ce dossier repose sur la version déclarée **0.9.0**, commit [`1bdb78cfc7ba27d708d3f8c014b803f89af57077`](https://github.com/pulsemyit/Palmi/commit/1bdb78cfc7ba27d708d3f8c014b803f89af57077). La version candidate et son périmètre restent à approuver avec un CESTI et le Centre de certification national de l'ANSSI.

**Mise à jour du 24 décembre 2026 (#63).** La cible (02), les menaces (05) et la matrice (09) sont passées en révision 0.2 et décrivent la version déclarée **0.17.20**, commit `6a971e719d633ace5fe35376e70370327f5880c9`. Le guide d'installation (06) porte aussi sur 0.17.20 (#71). Les autres documents restent rédigés sur la base du 4 décembre ; cet écart est suivi par la réserve RES-16 de la cible.

**Réponses de l'humain du 24 décembre 2026.** L'humain a confirmé les orientations du profil certifié `RMM_PROFILE=cspn` et l'exclusion des fonctions de l'offre hébergée (DS-04, #65), tranché le profil d'authentification privilégiée (DS-05, #68) et retenu une double coupure de la mise à jour automatique de l'agent (DS-06, #63). **Rien de cela n'est encore développé ni prouvé** ; détail au §6.2 de la [cible](02-cible-de-securite.md).

Il apporte une analyse statique des frontières de sécurité, un projet de cible, les documents de préparation, un plan de 46 tests et leur suivi dans GitHub. Il ne constitue ni une évaluation indépendante, ni un certificat, ni une déclaration de conformité. Les corrections de code, les essais du candidat et les pièces de tiers restent à produire.

**Pilotage : [issue #61](https://github.com/pulsemyit/Palmi/issues/61).** Le [registre](14-registre-issues.md) rapproche les 58 issues préexistantes, cette issue centrale et les 22 nouveaux travaux #62–#83. Le [suivi d'évaluation](15-suivi-evaluation.md) précise les décisions et les conditions de passage entre étapes.

## Lire le dossier

Pour décider du projet, commencer par **00, 01, 02, 15 et 16**. Pour réaliser les corrections et rassembler les preuves, utiliser **03 à 11 et 14**. Pour consulter un laboratoire et préparer la remise, utiliser **12 et 13**, en conservant toutes les réserves de version et de périmètre.

| Document | Usage | Nature / état |
| --- | --- | --- |
| [00 — Synthèse de la revue](00-synthese-audit.md) | Constats, méthode, limites et ordre de travail | Analyse statique préparatoire |
| [01 — Référentiel et livrables](01-referentiel-et-livrables.md) | Textes applicables, versions, responsabilités | Sources officielles repérées ; textes non obtenus signalés |
| [02 — Cible de sécurité](02-cible-de-securite.md) | Produit, biens, acteurs, menaces, fonctions et interfaces | Projet de fourniture d'évaluation, à approuver |
| [03 — Architecture et flux](03-architecture-et-flux.md) | Frontières, autorisations, composants et données | Description du code étudié, à figer sur le candidat |
| [04 — Mécanismes cryptographiques](04-mecanismes-cryptographiques.md) | Primitives, protocoles, clés, stockage et cycle de vie | Base de fourniture cryptographique, paramètres effectifs à joindre |
| [05 — Menaces et risques](05-menaces-et-risques.md) | Scénarios, mesures, écarts et arbitrages | Analyse éditeur, sans atelier EBIOS revendiqué |
| [06 — Installation sécurisée](06-installation-securisee.md) | Profil proposé et recette de mise en service | Projet de guide, certaines mesures restent à implémenter |
| [07 — Administration et utilisation](07-administration-utilisation.md) | Habilitations, opérations, audit, secours et mises à jour | Projet de guide, à éprouver par un tiers |
| [08 — Évaluation préparatoire et recette](08-plan-evaluation-et-recette.md) | 46 cas, banc, résultats attendus et fiche de preuve | Plan ; nouvelles campagnes non exécutées |
| [09 — Matrice exigences/preuves](09-matrice-exigences-preuves.md) | Référentiel, CDC, menaces, fonctions, tests et issues | Traçabilité ; preuves dynamiques à produire |
| [10 — Configuration et livraison](10-configuration-et-livraison.md) | Versions, provenance, dépendances, signatures et gel | Chaîne relevée sur une version publiée, outil de paquet ; artefacts candidats non gelés, réglages de Sève à prouver |
| [11 — Vulnérabilités et maintenance](11-vulnerabilites-et-maintenance.md) | Signalement, correction, support, incidents et continuité | Politique existante décrite ; engagements nouveaux à approuver |
| [12 — Dossier administratif](12-dossier-administratif.md) | Ce que l'éditeur doit fournir, demande officielle, laboratoires agréés, demande de devis, indépendance, financement, bordereau | Révision 0.2 du 25 décembre 2026 ([#81](https://github.com/pulsemyit/Palmi/issues/81)) ; rien n'est envoyé ni signé, formulaire V14.8 repéré mais non obtenu |
| [13 — Manifeste d'évaluation](13-manifeste-evaluation.json) | Source de référence, empreintes documentaires et statut des preuves | Inventaire préparatoire ; aucun binaire ni certificat inventé |
| [14 — Registre des issues](14-registre-issues.md) | 81 lignes de suivi, état de revue et preuve de clôture | Photographie du 4 décembre, à actualiser |
| [15 — Suivi de l'évaluation](15-suivi-evaluation.md) | Décisions, rôles à affecter, étapes, échanges et remise | Tableau de pilotage initial |
| [16 — Périmètre et applicabilité](16-perimetre-et-applicabilite.md) | Inventaire fermé des composants, variantes, interfaces et dépendances ; options de périmètre ; applicabilité du référentiel ; questions au CESTI | Choix retenus par délégation (« réponse de l'agent local, pas un accord humain ») : D-01 option A, Windows x86_64 seul, auto-hébergement seul, accès dédié au dépôt privé ; nom et parties en attente de l'éditeur ([#62](https://github.com/pulsemyit/Palmi/issues/62)) |
| [19 — Inventaire et SBOM](19-inventaire-et-sbom.md) | Composants de chaque artefact du périmètre, preuves, contrôle d'échantillon ; méthode de SBOM | Relevé sur 0.17.20 prise comme échantillon, à refaire sur le candidat ; SBOM CycloneDX retenue, production à chaque version à développer ([#74](https://github.com/pulsemyit/Palmi/issues/74)) |
| [20 — Preuves et couverture](20-preuves-et-couverture.md) | Classement des 46 essais, tests cités, fiches de preuve, revue de gel | Méthode proposée ; un historique collecté, aucun essai réussi sur un candidat ([#78](https://github.com/pulsemyit/Palmi/issues/78)) |
| [21 — Essai d'installation et de reprise](21-essai-installation-et-reprise.md) | Protocole pour un tiers : installation, sauvegarde, restauration, cas de reprise ; procès-verbal à remplir | Prêt à jouer ; répété par l'éditeur sur la 0.17.24, relecteur, banc et domaines à désigner ([#79](https://github.com/pulsemyit/Palmi/issues/79)) |

La numérotation est un classement interne. Elle ne prétend pas être la liste officielle de formulaires ANSSI. Le document 01 distingue les fournitures de l'éditeur, les documents d'appui, le rapport du CESTI et la décision de certification. Le formulaire CER-F-01 devra être renseigné dans sa version officielle applicable ; le document 12 en prépare les données sans le remplacer.

## Décisions prioritaires

1. **Cadrer le produit entier et l'IA** : auto-hébergement proposé, console/serveur/agent, dépendances, OS et fonctions retenus. Le profil initial Windows x86_64 et l'exclusion de l'IA sont des propositions, non des décisions acquises. Voir [#62](https://github.com/pulsemyit/Palmi/issues/62), [#63](https://github.com/pulsemyit/Palmi/issues/63) et [#65](https://github.com/pulsemyit/Palmi/issues/65).
2. **Traiter les frontières prioritaires** : transfert de machines [#2](https://github.com/pulsemyit/Palmi/issues/2), authenticité des mises à jour [#39](https://github.com/pulsemyit/Palmi/issues/39), révocation [#67](https://github.com/pulsemyit/Palmi/issues/67), authentification privilégiée [#68](https://github.com/pulsemyit/Palmi/issues/68) et autorisations IA [#66](https://github.com/pulsemyit/Palmi/issues/66).
3. **Figer et éprouver une livraison** : nomenclature [#74](https://github.com/pulsemyit/Palmi/issues/74), provenance [#75](https://github.com/pulsemyit/Palmi/issues/75), preuves Sève/OS [#78](https://github.com/pulsemyit/Palmi/issues/78), recette externe [#79](https://github.com/pulsemyit/Palmi/issues/79) et révalidation du passif [#82](https://github.com/pulsemyit/Palmi/issues/82).
4. **Organiser l'évaluation indépendante** : dossier administratif et devis [#81](https://github.com/pulsemyit/Palmi/issues/81), remise contrôlée [#83](https://github.com/pulsemyit/Palmi/issues/83). Aucun budget ferme ni délai de certification n'est établi sans périmètre et offre du laboratoire.

## Règles de preuve et de mise à jour

Chaque constat conserve le SHA étudié. Une branche mouvante ou une capture sans version ne suffit pas à démontrer la correction. Chaque réussite revendiquée doit renvoyer à un résultat, une configuration et des artefacts identifiables. Les preuves historiques et les tests seulement présents dans le dépôt sont signalés comme tels.

Conformément à `CLAUDE.md`, les tests produit passent par Sève. La préparation n'a exécuté aucun de ces 46 nouveaux cas et n'a pas récupéré les journaux détaillés de la gate historique. Les contrôles effectués pour cette livraison documentaire portent sur les fichiers, identifiants, liens et empreintes ; ils ne valent pas tests de sécurité du produit. La conservation des preuves et la revue de gel (`node tools/cspn/dossier.mjs --gel`) sont décrites dans le [document 20](20-preuves-et-couverture.md).

Ne pas recopier des secrets, données de clients ou détails d'exploitation non publiés dans les issues. Suivre [SECURITY.md](../../../SECURITY.md) pour les informations sensibles et convenir du canal de remise avec le CESTI. Les champs non connus restent explicitement à renseigner. Après chaque modification de cette préparation, recalculer les empreintes des documents dans le manifeste avec `node tools/cspn/dossier.mjs --write` ; le manifeste s'exclut de sa propre liste d'empreintes. Le job `dossier-cspn` de la CI (`seve test` et gate du land) refuse un dossier dont les empreintes, les liens relatifs, les cas d'essai du plan ou les chantiers du registre ne concordent plus avec le manifeste, dont un test cité a disparu, ou dont un résultat n'a pas sa fiche. Ce contrôle porte sur le dossier, pas sur la sécurité du produit.
