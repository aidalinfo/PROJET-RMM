# Référentiel et fournitures pour la préparation CSPN

| Métadonnée | Valeur |
| --- | --- |
| Référence documentaire | RMM-CSPN-REF-001 |
| Révision | 0.1 — brouillon de préparation, à valider avec le CESTI et le CCN |
| Date de vérification des sources | 4 décembre 2026 |
| Produit étudié | PROJET-RMM, version déclarée 0.9.0 |
| Révision du code examinée | `1bdb78cfc7ba27d708d3f8c014b803f89af57077` |
| Propriétaire proposé | Responsable de la démarche CSPN désigné par Pulse myIT |
| Approbation | Non obtenue ; aucun dépôt de demande ni certificat n'est revendiqué |

## 1. Objet et limites de ce dossier

Ce dossier prépare une évaluation indépendante d'un produit identifié. Il rassemble une proposition de périmètre, la description des mécanismes présents, les écarts constatés et les éléments qui restent à produire. Il ne constitue ni une évaluation officielle, ni un rapport technique d'évaluation de CESTI, ni une attestation de conformité.

Le périmètre de travail proposé est une installation auto-hébergée comprenant la console, les services serveur et l'agent Windows, dans des versions et configurations à figer. Linux, macOS, Android et les fonctions d'automatisation par IA sont des variantes à examiner explicitement. Les options retenues par l'éditeur doivent être discutées avec le laboratoire ; leur absence de la première configuration ne suffit pas à démontrer leur isolation.

Une revue du dépôt peut établir l'existence d'un contrôle et détecter des incohérences. Elle ne démontre pas à elle seule sa résistance en exploitation, les permissions effectives d'un binaire installé, la configuration du cloud ou la provenance d'une livraison. Chaque affirmation de sécurité devra donc être associée à une preuve portant sur les artefacts effectivement remis.

## 2. Références officielles identifiées

Les numéros ci-dessous proviennent du [catalogue ANSSI CSPN][CAT]. Le catalogue est la porte d'entrée à consulter avant le dépôt. La consultation a permis de lire intégralement les références marquées **L**. **C** signifie que la version est confirmée dans le catalogue, mais que le corps du fichier actuel n'a pas pu être récupéré pendant cette préparation. Une ancienne édition consultable n'est pas assimilée à la version actuelle.

| Référence | Version identifiée | Lecture | Rôle dans le projet |
| --- | --- | --- | --- |
| ANSSI-CSPN-CER-P-01 | 7.0 | C | Procédure de certification et recevabilité |
| ANSSI-CSPN-CER-P-02 | 5.0 | L | Critères et activités d'évaluation |
| ANSSI-CSPN-NOTE-09 | 1.0 | L | Structure de la cible de sécurité |
| ANSSI-CSPN-NOTE-01 | 4.0 | L | Structure du RTE du laboratoire |
| ANSSI-CSPN-CER-F-01 | 14.8 | C | Formulaire officiel de demande |
| ANSSI-CC-CRY-P-01 | 5.0 | C | Analyse cryptographique |
| Fournitures cryptographiques | 1.2 | L | Description des mécanismes |
| ANSSI-CSPN-MAI-P-01 | 1.1 | C | Continuité d'assurance |
| ANSSI-CSPN-MAI-F-01 | 4.0 | C | Demande de confirmation d'impact |
| ANSSI-CC-VUL-P-01 | 1.0 | C | Gestion des vulnérabilités |
| ANSSI-CC-NOTE-27 | 1.0 | C | Recherche de vulnérabilités publiques |
| ANSSI-CC-NOTE-20 | 1.0 | C | Mise en œuvre des évaluations |
| ANSSI-CC-NOTE-21 | 1.0 | C | Évaluation d'une gamme |
| ANSSI-CSPN-NOTE-06 | 1.2 | C | Déploiement sur infrastructure cloud |
| ANSSI-CSPN-NOTE-08 | 1.1 | C | Applications mobiles |
| ANSSI-CC-MAR-P-01 | 2.1 | C | Usage de la marque |
| ANSSI-CSPN-CER-F-04 | 1.0 | C | Poursuite d'évaluation, si applicable |

Les dates de CER-P-01 v7.0 (**12 mai 2026**) et CRY-P-01 v5.0 (**30 juin 2026**) sont également corroborées dans l'annexe B du [rapport officiel ANSSI-CSPN-2026/23][R2026]. CER-P-02 v5.0 est daté du 12 juillet 2024 et applicable depuis le 1er septembre 2024.

**Action avant tout dépôt :** obtenir les éditions actuelles non lues, enregistrer leurs empreintes et faire approuver la liste d'applicabilité par le laboratoire. Les délais précis, charges, modalités de changement pendant l'évaluation et engagements du formulaire seront vérifiés dans CER-P-01 v7.0 et CER-F-01 v14.8. Les chiffres provenant d'anciennes éditions ne sont pas contractualisés par ce dossier.

La NOTE-07 concerne le contrôle d'accès **physique** ; son intitulé ne suffit pas à la rendre applicable au RBAC logiciel du RMM. Le choix de NOTE-06, NOTE-08 et NOTE-21 dépendra des configurations réellement présentées.

## 3. Ce que l'évaluation doit établir

[CER-P-02][CRITERES] articule l'évaluation autour de cinq activités : examen de la cible et de la cryptographie, installation, analyse documentaire et des processus, conformité des mécanismes, puis résistance aux attaques. La protection de l'hôte fait partie du problème : pour ce RMM, les privilèges du service agent et les opérations distantes doivent donc être examinés.

Les fournitures obligatoires au démarrage comprennent la cible de sécurité, les fournitures cryptographiques applicables et les guides opérationnels. Les documents de cycle de vie sont classés parmi les fournitures facultatives par le §4.1.2 ; cela ne dispense pas de justifier la sécurité de la génération et de la livraison lorsque celles-ci conditionnent une fonction revendiquée.

Un résultat d'audit automatisé n'est pas une décision CSPN. Les recommandations internes de ce dossier, par exemple une SBOM exploitable, une politique d'habilitation ou une campagne de tests multi-organisations, sont des moyens de préparation. Leur statut formel doit être rattaché à une exigence, à une fonction annoncée ou à une décision du CCN, et pas seulement au nom d'un outil.

## 4. Plan de contrôle de la cible de sécurité

La matrice suivante repère les exigences de [NOTE-09][CIBLE] sans remplacer le texte officiel.

| Identifiants | Contrôle documentaire |
| --- | --- |
| E_CSPN_ST_1–3 | Chapitres complets, compréhension par les utilisateurs, présentation loyale |
| E_CSPN_ST_4–6 | Produit complet, frontières, version et fonctionnalités |
| E_CSPN_ST_7–8 | Concepteurs identifiés et domaines d'agrément |
| E_CSPN_ST_9–10 | Environnement et position de confiance de chaque composant |
| E_CSPN_ST_11 | Dépendances, versions, maintenance et modifications |
| E_CSPN_ST_12–14 | Biens, utilisateurs humains et systèmes ; accès physique si pertinent |
| E_CSPN_ST_15 | Interfaces restant opérées par le développeur, notamment les mises à jour |
| E_CSPN_ST_16–17 | Mesures environnementales, responsabilités et menaces réalistes |
| E_CSPN_ST_18–20 | Fonctions de sécurité, couverture des menaces et admissibilité |
| E_CSPN_ST_21–23 | Interfaces, surface d'attaque et fonctions désactivées |

Pour une solution client-serveur, l'agent et le serveur doivent être pris en compte. Un composant fourni par l'éditeur et non maîtrisé par l'utilisateur ne peut être écarté par une simple hypothèse de confiance. Certaines annexes techniques peuvent être retirées de la version publique de la cible ; elles restent nécessaires au dossier d'évaluation.

### Application proposée au RMM

La cible devra permettre de répondre concrètement à ces questions :

- Quel ensemble de binaires, d'images, de migrations et de paramètres correspond au produit livré ?
- La console, les services Rust et le relais sont-ils déployés sur un même hôte ou sur plusieurs ? Où s'arrêtent les canaux chiffrés ?
- Quels utilisateurs peuvent administrer l'instance, une organisation, un groupe ou une machine ? Quels comptes techniques peuvent déclencher une opération ?
- Quel poste, navigateur ou agent peut être malveillant sans invalider les protections revendiquées ?
- Quelle propriété empêche une opération autorisée pour un client d'atteindre un autre client ?
- Comment les identités d'agents, les clés, les jetons et les mises à jour sont-ils acceptés, renouvelés et révoqués ?
- Quelles fonctions restent accessibles quand une option est désactivée dans la console ?
- Quel contrôle déterministe borne les appels MCP et les demandes générées par une IA ?
- Comment un exploitant constate-t-il une configuration non admissible et revient-il à une configuration prise en charge ?

Ces questions sont une grille de travail spécifique au projet, et non une liste de vulnérabilités constatées.

## 5. Cryptographie : dossier à constituer

Le guide actuel [ANSSI-PG-083 v3.00 du 20 mars 2026][PG083] distingue règles, recommandations et exigences liées à une prétention de sécurité post-quantique. Une affirmation de résistance quantique doit donc être explicite. L'absence de mécanisme post-quantique n'est pas, à elle seule, une conclusion d'échec CSPN. Pour les primitives classiques, la conformité des tailles ne suffit pas : protocole, gestion des clés et implémentation restent à examiner.

Le [guide de sélection d'algorithmes][SELECTION] complète PG-083. Il ne transforme pas toute bibliothèque utilisant un algorithme standard en composant validé par l'ANSSI. Les fournisseurs cryptographiques utilisés selon les systèmes et architectures doivent être identifiés séparément.

En suivant les [fournitures cryptographiques][FOURNITURES], le dossier présentera le produit, ses propriétés attendues, les mécanismes et protocoles, les formats, la génération d'aléa et le cycle de vie des clés. Les spécifications doivent être suffisamment précises pour comprendre les constructions, les paramètres et les conditions d'erreur. Le code des primitives et leurs appels doivent être rendus accessibles au laboratoire selon CRY-P-01 dans sa version applicable.

### Inventaire concret à remettre

Pour chaque usage — TLS, authentification des agents, jeton console/API, contrôle du relais, stockage d'un secret, signature d'une mise à jour, empreinte d'un fichier — produire une ligne contenant :

| Champ | Contenu attendu pour le RMM |
| --- | --- |
| Usage et propriété | Confidentialité, authenticité, intégrité, anti-rejeu ou autre propriété précisément formulée |
| Implantation | Fichier et fonction, bibliothèque, version verrouillée, fournisseur et options de compilation |
| Paramètres | Algorithme, taille de clé, protocole, suite, encodage, nonce, tag et paramètres de dérivation |
| Identités | Partie authentifiée, racines de confiance, identifiant d'organisation ou de machine lié au message |
| Gestion des clés | Création, propriétaire, stockage, droits, durée, rotation, révocation, sauvegarde et destruction |
| Aléa | API système appelée, erreurs possibles, comportement au démarrage et absence de repli faible |
| Limites | Volumes, durée, épuisement des compteurs, rejeu, réutilisation et retour à une ancienne version |
| Vérification | Tests positifs, négatifs, vecteurs publics applicables et preuve de configuration effective |

Ce tableau est un format de collecte proposé pour le projet. Un champ inconnu doit rester identifié comme tel ; il ne doit pas recevoir une valeur par défaut supposée sûre.

## 6. Registre des livrables et responsabilités

| Livrable | Producteur / validation | Nature et état attendu |
| --- | --- | --- |
| Formulaire CER-F-01 actuel | Commanditaire, développeur, CESTI selon les signatures prévues | Demande officielle ; compléter les coordonnées légales, engagements et signatures réels, sans les inventer |
| Cible de sécurité | Éditeur ; revue CESTI puis recevabilité CCN | Fourniture formelle ; périmètre, hypothèses et propriétés encore à approuver |
| Dossier cryptographique et sources associées | Éditeur ; analyse par le laboratoire compétent | Fourniture formelle applicable au RMM ; versions et paramètres à prouver |
| Guides d'installation, d'administration et d'utilisation sécurisées | Éditeur ; revue CESTI | Fournitures formelles ; commandes et paramètres vérifiés sur la configuration candidate |
| Produit, plateforme et jeux de comptes de test | Éditeur / exploitant du banc | Fournitures techniques ; reproductibles sans accès à un parc client |
| Inventaire de livraison et empreintes | Éditeur | Moyen de maîtriser la version ; aucune empreinte de binaire ne doit être fabriquée à partir du seul SHA Git |
| Architecture et cartographie des flux | Éditeur | Pièces de soutien à la cible et à la cryptographie |
| Analyse de menaces et matrice des permissions | Éditeur / responsable sécurité | Pièces de soutien propres au RMM ; ne pas annoncer un EBIOS complet si les ateliers n'ont pas eu lieu |
| Inventaire de dépendances / SBOM et traitement des avis | Éditeur | Pièces de soutien à l'inventaire des composants et à la recherche de vulnérabilités |
| Plan de tests et résultats internes | Éditeur | Préparation et preuves ; résultats distincts des futurs essais indépendants |
| Procédure de livraison et maintenance | Éditeur | Cycle de vie proposé ; validation des engagements et de leur faisabilité |
| Registre d'écarts et suivi des corrections | Éditeur | Chaque écart relié au code, à une issue, à un test et à une preuve de clôture |
| Rapport technique d'évaluation (RTE) | **CESTI** | Résultat indépendant conforme à NOTE-01 ; non produit dans cette préparation |
| Analyse cryptographique indépendante | CESTI / intervenant compétent suivant CRY-P-01 | Résultat indépendant, éventuellement inclus dans le RTE |
| Rapport de certification et certificat | **ANSSI** | Décision future ; ni gabarit rempli ni certificat anticipé dans ce dépôt |
| Dossier de continuité d'assurance | Commanditaire, CESTI si demandé, CCN | À préparer lors d'une évolution après certification, selon MAI-P-01 |

[NOTE-01][RTE] exige du laboratoire un rapport structuré, des fiches de tests et une classification des vulnérabilités. Une fiche interne facilitera la transmission si elle précise : identifiant, version, fonction, prérequis, opérations, attendu, observé, pièces jointes et conclusion. Le laboratoire reste responsable de sa stratégie et de ses résultats.

## 7. Décisions à obtenir et pièces à geler

### Décisions de cadrage

1. **Éditeur et commanditaire.** Confirmer les personnes morales, coordonnées, pouvoirs de signature et le titulaire souhaité du futur certificat.
2. **Produit.** Fixer le nom commercial, une version de référence et la liste des composants distribués ensemble.
3. **Configuration.** Choisir systèmes, architectures, mode de déploiement, fonctionnalités activées et conditions d'administration.
4. **Laboratoire.** Vérifier les domaines d'agrément nécessaires pour les parties logiciel, web et cryptographie ; demander un chiffrage sur la cible proposée.
5. **Éligibilité.** Faire accepter la portée fonctionnelle, la complexité, les variantes et la place de l'IA. La [FAQ ANSSI][FAQ] exclut une sécurité reposant sur de l'IA et demande un échange avec le CCN pour une intégration fonctionnelle d'IA.
6. **Référentiel.** Faire confirmer l'application de CER-P-01 v7.0, les notes spécifiques et les guides transverses. Les exigences MFA, TLS et durcissement Linux doivent être discutées au niveau de leurs dispositions applicables ; elles ne sont pas globalement déclarées facultatives.

### Paquet de livraison proposé

Le paquet remis devrait contenir un manifeste unique reliant : tag et commit, sources, binaires Windows, images serveur par digest, migrations, fichiers de configuration expurgés, dépendances exactes, guides révisés, cible révisée et preuves. Chaque document possède un identifiant, une révision, un propriétaire, une date et un état d'approbation. Les secrets de test sont remis séparément ; les secrets de production n'entrent jamais dans le paquet.

Le banc utilise des organisations et postes fictifs, des rôles distincts et des comptes capables d'exercer les cas de refus. Son installation doit pouvoir être refaite à partir des seules fournitures. Les actions de correction pendant l'évaluation seront soumises aux règles du schéma et aux décisions du CCN ; le dépôt de développement peut continuer à évoluer, mais ne remplace pas automatiquement la version remise.

## 8. Maintenance et communication

La [FAQ officielle][FAQ] indique une validité CSPN maximale de trois ans, une portée attachée à une version et à des fonctions définies, et une certification non garantie. Une nouvelle release ne reçoit pas automatiquement le statut d'une précédente version. La procédure CSPN de continuité d'assurance doit être appliquée aux changements ; la procédure CC de même nom ne doit pas être substituée silencieusement.

Le dispositif proposé pour le projet comprend un responsable de traitement, un canal privé de signalement, la surveillance des dépendances, un registre d'impact sur la version candidate ou certifiée, les décisions de correction et les notifications exigées. Les délais réglementaires ou de notification au CCN doivent être repris de VUL-P-01 et du dossier contractuel effectivement approuvés, sans inventer un délai ANSSI.

Les formulations autorisées à ce stade sont « préparation à une éventuelle évaluation CSPN » et « périmètre candidat ». « Certifié ANSSI », « agréé ANSSI », « qualifié » ou l'apposition du Visa ne correspondent pas à l'état de cette démarche.

## 9. Conditions de passage à un dépôt de demande

- Les éditions courantes marquées **C** ont été lues, archivées et ajoutées au registre d'applicabilité.
- Le périmètre candidat est discuté avec un CESTI compétent et les points nécessitant une décision du CCN sont identifiés.
- Les issues bloquantes ont des preuves de correction et de non-régression, ou une décision de cadrage explicite.
- Les guides décrivent une configuration réelle, obtenue à partir d'une installation neuve.
- La cible ne revendique que des fonctions présentes dans les artefacts remis.
- L'inventaire cryptographique, les dépendances, les interfaces et la matrice des permissions sont complets pour le périmètre.
- Les tests internes sont datés et rattachés au commit ainsi qu'aux binaires utilisés ; les tests non exécutés restent signalés.
- Le formulaire officiel courant est complété par les personnes habilitées et accompagné des pièces demandées.

La [page du référentiel CCN][DEPOT] décrit l'envoi électronique des demandes à `certification@ssi.gouv.fr`, avec le formulaire et les fournitures nécessaires. Ce dossier ne déclenche aucun envoi.

## Sources

Sources ANSSI consultées le 4 décembre 2026. Les pages de catalogue établissent les versions annoncées ; elles ne remplacent pas la lecture des PDF et formulaires. Les références officielles courantes restent prioritaires en cas d'écart avec cette synthèse.

[CAT]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/certification-de-produits/referentiel-dexigences-pour-la-certification/documents-applicables-certification-de-securite-de-premier-niveau/
[CRITERES]: https://cyber.gouv.fr/sites/default/files/document/ANSSI-CSPN-CER-P-02%20Criteres_pour_evaluation_en_vue_d%27une_CSPN_v5.0.pdf
[CIBLE]: https://cyber.gouv.fr/sites/default/files/document/ANSSI-CSPN-NOTE-09%20Contenu%20et%20structure%20de%20la%20cible%20de%20s%C3%A9curit%C3%A9%20CSPN_v1.0.pdf
[RTE]: https://cyber.gouv.fr/sites/default/files/document/ANSSI-CSPN-NOTE-01%20Contenu%20et%20structure%20du%20RTE%20CSPN_v4.0.pdf
[FOURNITURES]: https://cyber.gouv.fr/sites/default/files/2022-08/FournituresCrypto-v1-2%5B1%5D.pdf
[PG083]: https://messervices.cyber.gouv.fr/documents-guides/anssi-guide-mecanismes-crypto-3.00.pdf
[SELECTION]: https://messervices.cyber.gouv.fr/documents-guides/anssi-guide-selection_crypto-1.0.pdf
[R2026]: https://messervices.cyber.gouv.fr/visas/ANSSI-CSPN-2026-23-rapport.pdf
[FAQ]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/faq-qualification-certification/
[DEPOT]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/certification-de-produits/referentiel-dexigences-pour-la-certification/
