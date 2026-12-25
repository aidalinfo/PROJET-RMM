# Matrice exigences, code, tests et preuves

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-TRACE-001 |
| Révision / date | 0.2 — 24 décembre 2026 (DOS-02 / #63) |
| État | Matrice de préparation ; aucun verdict de conformité ou d'évaluation indépendante |
| Base | PALMI (PROJET-RMM) 0.17.20, commit `6a971e719d633ace5fe35376e70370327f5880c9` |
| Propriétaire proposé | Responsable sécurité produit, à nommer |
| Issue de consolidation | [DOS-02 / #63][i63] ; exécution et preuves [DOS-06 / #78][i78] |

## 1. Lecture et portée de la matrice

Cette matrice relie trois niveaux distincts : **F**, exigence formelle du référentiel identifié ; **P**, exigence propre au produit issue du [CDC](../../CDC.md) ; **R**, mesure de préparation choisie par l'éditeur. L'association d'un test interne à une exigence formelle décrit un moyen de produire une preuve ; elle ne transforme pas ce test en exigence universelle de l'ANSSI.

Les fonctions `FS-01` à `FS-12`, menaces `T-01` à `T-11`, biens et hypothèses sont définis dans [02 — cible](02-cible-de-securite.md). Les cas `TEST-01` à `TEST-46` sont définis dans [08 — plan de recette](08-plan-evaluation-et-recette.md). Les références de code servent à retrouver un mécanisme observé. Elles ne prouvent ni son efficacité ni l'absence de chemins alternatifs.

**État commun des preuves dynamiques sur artefact candidat : À PRODUIRE.** Les essais TEST-xx n'ont pas été exécutés. La révision 0.2 rapporte seulement, au §5, les résultats d'exécution des tests du dépôt lus dans les journaux Sève (type EXE). Le statut CI signalé dans 08 et les anciennes recettes ne remplacent pas des résultats acquis sur les artefacts candidats. Une issue fermée n'est pas une preuve suffisante. Les tableaux n'attribuent donc aucun état « conforme », « réussi » ou « certifié ».

### Types de preuve à enregistrer

| Code | Nature | Contenu et limite |
| --- | --- | --- |
| STAT | Revue statique | Chemin, commit, mécanisme et limite observés ; ne vaut pas résultat dynamique |
| DOC | Document versionné | Révision du document et relecteur ; brouillon tant que non approuvé |
| DEC | Décision | Auteur habilité, date, objet, périmètre et réserves ; distingue décision éditeur et décision CCN |
| DYN | Essai | Banc, artefacts, attendu, observé, mesures, verdict et preuve expurgée ; **à produire** |
| LIV | Livraison | Tag, commit, signatures, empreintes et digests des fichiers réellement remis ; à compléter |
| EXE | Exécution des tests du dépôt | Identifiant du job Sève, date, révision et résultat lus dans le journal ; ne vaut pas essai sur artefact candidat |

Les éditions courantes **CER-P-01 v7.0** et **CRY-P-01 v5.0**, ainsi que le formulaire courant, restent à récupérer et à confronter intégralement au dossier. [#62][i62] porte ce préalable. Le [référentiel 01](01-referentiel-et-livrables.md) distingue les documents lus des versions seulement confirmées par le catalogue. La portée de cette matrice sera revue après cette confrontation.

## 2. Exigences formelles : cible de sécurité NOTE-09

La colonne « objet » est un repère synthétique ; le [texte officiel NOTE-09][NOTE09] reste la référence. Le texte n'a pas pu être relu le 4 décembre 2026 lors de la préparation de la révision 0.2 (accès automatisé refusé par le site) : la confrontation mot à mot est une réserve (RES-01 de la [cible](02-cible-de-securite.md)). Les sections citées sont celles de la cible en révision 0.2.

États du contrôle : **traitée, à valider** (le contenu attendu est rédigé et sourcé ; il reste la revue technique signée et la revue CESTI) ; **partielle** (un élément manque, nommé dans la réserve) ; **non satisfaite** (la condition n'est pas remplie à la base de description).

| Exigence F | Objet du contrôle | Traitement dans la cible 0.2 | État du contrôle | Réserves et décisions | Issues |
| --- | --- | --- | --- | --- | --- |
| E_CSPN_ST_1 | Complétude des chapitres | 02 §1 à §7 | Partielle | RES-01 (plan à confronter au texte), RES-14 (revue signée) | [#62][i62], [#63][i63] |
| E_CSPN_ST_2 | Compréhension par les utilisateurs | 02, conventions de lecture ; [07](07-administration-utilisation.md) | Partielle | TEST-45 à produire ; RES-14 | [#72][i72], [#76][i76] |
| E_CSPN_ST_3 | Présentation loyale | 02 §3, mécanismes « non revendiqués » et formulations retirées | Traitée, à valider | Textes publics (CDC, README, guides) encore à aligner | [#63][i63], [#76][i76] |
| E_CSPN_ST_4 | Produit complet et frontières | 02 §1.1 et §1.4 | Partielle | RES-02, RES-15 ; DS-01 et DS-02 choisis par délégation (« réponse de l'agent local, pas un accord humain »), à confirmer ; DS-04 tranchée par l'humain (agents Windows x86_64 seuls, offre hébergée exclue), profil non développé | [#62][i62], [#65][i65] |
| E_CSPN_ST_5 | Version non ambiguë | 02 §1.1 ; [13](13-manifeste-evaluation.json) | Non satisfaite | RES-03 : aucune version candidate ni empreinte d'artefact ; l'outil de paquet qui les relève existe ([10](10-configuration-et-livraison.md) § 10) | [#75][i75], [#83][i83] |
| E_CSPN_ST_6 | Fonctionnalités et usage | 02 §1.3 et §3 | Traitée, à valider | — | [#63][i63], [#72][i72] |
| E_CSPN_ST_7 | Concepteurs identifiés | 02 §1.2 | Partielle | Personne morale et signataire à confirmer | [#74][i74], [#81][i81] |
| E_CSPN_ST_8 | Domaines d'agrément | 02 §1.2 | Partielle | Domaines confirmés par le CESTI et le CCN | [#62][i62], [#81][i81] |
| E_CSPN_ST_9 | Environnement d'emploi | 02 §1.4 et §2.3 ; [06](06-installation-securisee.md) | Partielle | Guide 06 sur 0.17.20, étapes serveur jouées par l'éditeur ; relecture extérieure et agent Windows à faire ; versions d'OS, d'hôte et de navigateur à figer ; TEST-01/16/44 | [#71][i71], [#79][i79] |
| E_CSPN_ST_10 | Position de confiance de chaque composant | 02 §1.4 (une catégorie P, E ou A par élément) et §2.2 | Traitée, à valider | Caddy et PostgreSQL en P par délégation (DS-01, DS-02), avis du laboratoire attendu (Q-04) ; RES-15 | [#62][i62], [#63][i63] |
| E_CSPN_ST_11 | Dépendances et maintenance | 02 §1.2 et §1.5 ; [10](10-configuration-et-livraison.md) | Partielle | RES-10 : SBOM par artefact, maintenance et correctifs, Caddy et PostgreSQL compris | [#74][i74], [#80][i80] |
| E_CSPN_ST_12 | Biens sensibles | 02 §2.1 | Traitée, à valider | — | [#63][i63] |
| E_CSPN_ST_13 | Utilisateurs humains et systèmes | 02 §2.2 | Traitée, à valider | Client OAuth lié à chaque demande d'action (#66) ; validité pour FS-12 seulement, hors profil | [#63][i63], [#66][i66], [#72][i72] |
| E_CSPN_ST_14 | Accès physique si applicable | 02 §2.3, H-06 ; §1.2 (NOTE-07 non appliquée) | Traitée, à valider | Applicabilité limitée à confirmer par le CESTI | [#62][i62], [#63][i63] |
| E_CSPN_ST_15 | Interfaces opérées par l'éditeur | 02 §2.2 et I-22 ; H-05 | Partielle | Opérateurs et droits de publication à prouver ([10](10-configuration-et-livraison.md) § 9, #75) | [#70][i70], [#75][i75] |
| E_CSPN_ST_16 | Mesures environnementales | 02 §2.3, H-01 à H-12 | Traitée, à valider | Acceptation des hypothèses par le CESTI | [#63][i63], [#71][i71], [#72][i72] |
| E_CSPN_ST_17 | Menaces, acteurs, interfaces, biens | 02 §2.4 ; [05](05-menaces-et-risques.md) | Traitée, à valider | — | [#63][i63] |
| E_CSPN_ST_18 | Fonctions et couverture | 02 §3 et argumentaire ; présent §5 | Partielle | RES-04 ; couverture partielle de T-01, T-04, T-05 ; DS-03 (par délégation) et DS-06 (réponse de l'humain) non réalisées (RES-17) ; DS-05 (réponse de l'humain) non réalisée | [#63][i63], [#78][i78] |
| E_CSPN_ST_19 | Catégories de fonctions admissibles | 02 §3 | Partielle | Qualification par le CCN ; FS-12 non revendiquée | [#62][i62], [#63][i63] |
| E_CSPN_ST_20 | Méthode pour fonctions particulières | 02 §3 (FS-12) et §5 | Non satisfaite | Avis du CCN sur l'IA absent | [#62][i62], [#65][i65] |
| E_CSPN_ST_21 | Surface d'attaque | 02 §4.1, interfaces I-01 à I-22, dont IPC et CLI | Partielle | RES-05, RES-12 ; TEST-16 | [#63][i63], [#73][i73] |
| E_CSPN_ST_22 | Interfaces documentées | 02 §4.2 (Nitro) et §4.3 (OpenAPI et hors OpenAPI) | Partielle | RES-05 : catalogue Better Auth à extraire de l'artefact | [#63][i63], [#65][i65], [#78][i78] |
| E_CSPN_ST_23 | Fonctions désactivées | 02 §5 | Partielle | RES-07 : MCP et OAuth coupés et testés dans le dépôt ; routes et exemptions Android, Stripe et formulaires encore montées ; RES-15 ; profil `RMM_PROFILE=cspn` retenu (DS-04), non développé ; RES-17 : mise à jour automatique de l'agent non désactivable, coupure retenue (DS-06) non développée ; TEST-26/27 | [#65][i65], [#78][i78] |

Bilan : 8 exigences traitées à valider (ST_3, 6, 10, 12, 13, 14, 16, 17), 13 partielles, 2 non satisfaites (ST_5, ST_20). Aucune n'est déclarée conforme : seule la revue technique signée puis la revue du CESTI peuvent clore une ligne.

Une exclusion reste une décision à obtenir. Le statut « non applicable » requiert une justification, un décideur et l'absence d'effet sur la surface d'attaque ; il ne remplace pas un essai manquant.

## 3. Exigences formelles : fournitures et activités CER-P-02

La distinction entre fournitures obligatoires et facultatives provient du §4.1 de [CER-P-02 v5.0][CER02]. Les activités suivantes appartiennent au laboratoire ; les travaux éditeur recensés ici les préparent.

| Référence / statut | Objet | Preuves éditeur proposées | Tests et issues |
| --- | --- | --- | --- |
| §4.1.1.1 — F, obligatoire | Cible et fournitures cryptographiques applicables | 02 et [04](04-mecanismes-cryptographiques.md), versions et sources associées | TEST-03/06/07/21/34/41/46 ; [#63][i63], [#64][i64] |
| §4.1.1.2 — F, obligatoire | Documentation opérationnelle, administration, installation/configuration | 06, 07 et avertissements propres au profil | TEST-01/08/15/16/17/40/45 ; [#71][i71], [#72][i72], [#79][i79] |
| §4.1.2 — fournitures facultatives | Processus de cycle de vie | 10 et [11](11-vulnerabilites-et-maintenance.md) ; preuves de génération/livraison utiles au RMM | TEST-02/35/36/37 ; [#74][i74], [#75][i75], [#80][i80] |
| §4.2 — activité CESTI | Analyse cible et cryptographie | Correspondance mécanismes, hypothèses et paramètres | TEST-46 ; [#62][i62], [#63][i63], [#64][i64] |
| §4.3 — activité CESTI | Installation et mise en œuvre | Paquet reproductible et instructions réellement suivies | TEST-01/16/45 ; [#71][i71], [#79][i79] |
| §4.4 — activité CESTI | Documentation et développement | Architecture, provenance, dépendances, limites et maintenance | TEST-35/36/37 ; [#74][i74], [#75][i75], [#80][i80] |
| §4.5 — activité CESTI | Conformité des fonctions et mécanismes | Matrice FS, fiches internes et paramètres mesurés | TEST-03 à TEST-31 selon fonction ; [#64][i64], [#78][i78] |
| §4.6.1 — activité CESTI | Résistance du produit | Banc isolé, limites de ressources et scénarios d'attaque contrôlés | TEST-11/13/24/25/32/33/34 ; [#66][i66]–[#70][i70], [#73][i73], [#78][i78] |
| §4.6.2 — activité CESTI | Impact sur le système hôte | Privilèges, permissions d'installation, IPC, arrêt des processus | TEST-07/19/20/33/44 ; [#73][i73], [#78][i78], [#82][i82] |
| §4.7 et NOTE-01 — activité CESTI | Résultats / RTE | Dossier des preuves à remettre, sans écrire un faux RTE | TEST-46 ; [#83][i83] |

**Toutes les preuves DYN de ce tableau restent à produire.** Une SBOM, un outil de scan, un niveau MFA choisi ou une politique de journalisation sont reliés à leur besoin et à leur applicabilité ; ils ne sont pas présentés comme une liste universelle suffisante à la CSPN.

## 4. Exigences propres au produit : CDC S1–S14 et C1–C5

Les intitulés ci-dessous reprennent les exigences du CDC §7.1 et §7.5. Les réserves signalent notamment les formulations à aligner sur les mécanismes réels. Tous les résultats dynamiques mentionnés sont **à produire** sur le candidat.

| ID P / exigence du CDC | Repères de code ou preuve statique | Fonctions / menaces | Essais et réserve | Issues |
| --- | --- | --- | --- | --- |
| S1 — Surface d'attaque minimale de l'agent | [agent](../../../crates/agent/src), [03](03-architecture-et-flux.md) | FS-04/06/11 ; T-03/06/08 | TEST-16/44 : aucun écouteur réseau de l'agent dans le code de production (cible I-19) ; IPC inventoriées en I-14 à I-18, à éprouver sur Windows | [#63][i63], [#73][i73], [#78][i78] |
| S2 — Pas de moteur de script embarqué | [Cargo.lock](../../../Cargo.lock), code agent et dispatch des commandes | FS-06 ; T-06 | Revue de dépendances et d'exécution ; TEST-20/46 en soutien, aucun moteur embarqué déduit d'un simple nom de bibliothèque | [#74][i74], [#76][i76], [#78][i78] |
| S3 — Chiffrement de bout en bout du transport | [tls.rs](../../../crates/agent/src/tls.rs), [handshake](../../../crates/protocol/src/handshake.rs) | FS-04 ; T-03 | TEST-05/06 : TLS épinglé + identité applicative ; aucun E2EE contre le serveur ni mTLS X.509 revendiqué | [#64][i64], [#70][i70], [#76][i76] |
| S4 — Identité non transférable | [keystore agent](../../../crates/agent/src/keystore.rs), [keystore Windows](../../../crates/agent-windows/src/keystore.rs) | FS-04/09 ; T-03/06/10 | TEST-07/41/44 : générée localement ne signifie pas matériellement non exportable | [#16][i16], [#64][i64], [#70][i70], [#76][i76] |
| S5 — Enrôlement contrôlé | [enrollment](../../../crates/server-core/src/repo/enrollment.rs), [gateway handshake](../../../crates/server-gateway/src/handshake.rs) | FS-05 ; T-03 | TEST-03/04/14 : validité, révocation, limite d'usage et concurrence | [#17][i17], [#18][i18], [#67][i67], [#70][i70] |
| S6 — Mise à jour d'agent sûre | [protocole update](../../../crates/protocol/src/update.rs), [tests update](../../../crates/agent/tests/update.rs), build | FS-07 ; T-05 | TEST-02/21/22/23 : profil visé (DS-03, par délégation) avec signature vérifiée à l'installation et mise à jour automatique coupée dans l'agent et sur le serveur (DS-06, réponse de l'humain) ; coupure à développer (RES-17) ; si elle reste active, TEST-21/23 demeurent exigibles | [#12][i12], [#39][i39], [#50][i50], [#75][i75], [#76][i76] |
| S7 — Cloisonnement multi-clients | [scope](../../../crates/server-core/src/scope.rs), dépôts, tests C3 | FS-02/03 ; T-02/04 | TEST-10/11/12/14 ; couverture complète à montrer | [#2][i2], [#18][i18], [#19][i19], [#67][i67], [#78][i78] |
| S8 — Journal d'audit non répudiable | [audit Rust](../../../crates/server-core/src/audit.rs), [audit console](../../../apps/console/server/lib/audit.ts) | FS-08 ; T-07/08 | TEST-28/29/30/31/43 : attribution et intégrité à démontrer ; propriétaire DB non couvert par une promesse absolue | [#6][i6], [#22][i22], [#24][i24], [#28][i28]–[#32][i32], [#51][i51], [#55][i55], [#58][i58], [#77][i77] |
| S9 — Consentement utilisateur configurable | [consent Windows](../../../crates/agent-windows/src/desktop/consent.rs), [desktop API](../../../crates/server-api/src/routes/desktop.rs) | FS-06 ; T-04/09 | TEST-17/18/25/44 : trois modes et arrêt en activité | [#49][i49], [#57][i57], [#67][i67], [#72][i72] |
| S10 — Moindre privilège côté console | [authz](../../../crates/server-core/src/authz.rs), [auth console](../../../apps/console/server/lib/auth.ts), tests rôles | FS-01/02 ; T-01/02/04 | TEST-08/09/10/13 : rôle, garde owner et changement de droits | [#8][i8], [#21][i21], [#24][i24], [#66][i66]–[#68][i68] |
| S11 — Secrets | Keystores, auth console, [configuration](06-installation-securisee.md), contexte build | FS-09/10 ; T-01/10 | TEST-07/35/38/41/43 : classifier stockage haché/chiffré, vérifier arguments, logs et artefacts | [#20][i20], [#37][i37], [#38][i38], [#59][i59], [#64][i64], [#71][i71] |
| S12 — Dépendances | [audit-dependances.sh](../../../tools/audit-dependances.sh), verrous, workflows | FS-07/09/11 ; T-05/08/10 | TEST-36/37/46 : revue de startup sans installation et veille sans nouveau commit | [#1][i1], [#10][i10], [#40][i40], [#41][i41], [#74][i74], [#75][i75], [#80][i80] |
| S13 — Revue de sécurité avant mise en production | Présent dossier ; [15](15-suivi-evaluation.md) | Toutes FS/T | DOC/DEC : compte rendu interne selon grille à identifier ; TEST-46 | [#78][i78], [#81][i81], [#82][i82], [#83][i83] |
| S14 — Plan opérateur restreint par IP source | [ip_allowlist API](../../../crates/server-api/src/routes/ip_allowlist.rs), Caddy et proxy | FS-09 ; T-01/02/11 | TEST-15/16 : IPv4/IPv6, relais spectateur et en-têtes forgés | [#9][i9], [#33][i33], [#71][i71], [#78][i78] |
| C1 — Toute requête porte une organisation | scope, auth API, routes de chaque ressource | FS-02/03 ; T-02 | TEST-11 ; documenter les exceptions d'administration d'instance | [#19][i19], [#25][i25], [#63][i63], [#76][i76], [#78][i78] |
| C2 — Filtrage dans l'accès aux données | [repo](../../../crates/server-core/src/repo), scope | FS-03 ; T-02 | TEST-11 : refus sans scope et identifiants directs | [#2][i2], [#19][i19], [#66][i66], [#78][i78] |
| C3 — Test automatisé d'étanchéité à chaque CI | [c3_etancheite](../../../crates/server-core/tests/c3_etancheite.rs), [c3_http](../../../crates/server-api/tests/c3_http.rs), tests console | FS-03 ; T-02 | TEST-11/12 ; résultat et couverture de toutes ressources à acquérir | [#19][i19], [#78][i78], [#82][i82] |
| C4 — Agent dans une seule organisation, changement tracé | Référentiels machines, commandes et planificateur | FS-03/05/08 ; T-02/04/07 | TEST-03/12/14/28 : transfert et liens/tâches antérieurs | [#2][i2], [#18][i18], [#67][i67], [#77][i77] |
| C5 — Audit cloisonné | repo audit, routes audit et exports | FS-03/08 ; T-02/07 | TEST-11/28/30 : filtre, export et purge | [#19][i19], [#22][i22], [#30][i30], [#77][i77], [#78][i78] |

**État des issues.** Constat du 24 décembre 2026 : parmi les issues citées dans cette matrice, sont closes [#2][i2], [#3][i3], [#4][i4], [#5][i5], [#6][i6], [#7][i7], [#8][i8], [#9][i9], [#10][i10], [#13][i13], [#14][i14], [#15][i15], [#16][i16], [#17][i17], [#18][i18], [#19][i19], [#20][i20], [#21][i21], [#23][i23], [#24][i24], [#25][i25], [#26][i26], [#27][i27], [#28][i28], [#29][i29], [#30][i30], [#31][i31], [#32][i32], [#33][i33], [#34][i34], [#35][i35], [#36][i36], [#37][i37], [#39][i39], [#40][i40], [#41][i41], [#46][i46], [#49][i49], [#50][i50], [#51][i51], [#54][i54], [#55][i55], [#56][i56], [#57][i57], [#58][i58], [#59][i59], [#61][i61], [#66][i66]. Elles restent dans les tableaux parce que l'essai associé doit encore être rejoué sur l'artefact candidat : la fermeture d'une issue atteste un correctif intégré, pas une preuve de certification.

Les liens groupés tels que « #28–#32 » désignent les tickets numérotés de l'intervalle, à consulter dans le [registre 14](14-registre-issues.md). Leur regroupement n'implique pas que leurs correctifs ou niveaux de preuve sont identiques.

## 5. Couverture des fonctions : preuves positives et de refus

Pour chaque fonction de la [cible](02-cible-de-securite.md) §3, le tableau donne au moins un test **positif** (cas accepté) et un test **de refus** (cas rejeté) présents dans le dépôt, sous la forme `fichier : test`. La colonne « Résultat » ne rapporte que des exécutions constatées dans les journaux Sève :

| Repère | Exécution consultée le 24 décembre 2026 | Portée |
| --- | --- | --- |
| EXE-R | Job `j_my0p9m7stugb7h10ls`, tests Rust hors base (Linux) | 1 339 tests `ok`, aucun échec ; chaque test Rust cité ci-dessous a été relevé `ok` dans ce job ou dans le suivant |
| EXE-D | Job `j_my0p9m7vwbkmyq6lyq`, tests Rust avec PostgreSQL | 289 tests `ok`, aucun échec ; même relevé |
| EXE-CI | Job `j_my0p9m85i8bevbaj9e`, intégration console sur PostgreSQL | 14 fichiers sur 14, 256 tests réussis |
| EXE-CU | Jobs `j_my0p9m81pvdwriaxiu` et `j_my1abo2dnac6mg79k3`, tests unitaires console | 78 et 12 fichiers réussis (90 au total) |
| EXE-B | Job `j_my0p9m87iif49z28r8`, scripts de sauvegarde | 96 cas TAP réussis |

Le run Sève `r_oqhcvc2utga63485` (24 décembre 2026, tâche t_mx9ikxamyd70 ; il précède d'un commit la base de description, #71, qui ajoute le contrôle d'installation, son modèle, leurs tests et des documents, sans modifier le code de l'agent, du serveur ni de la console) est entièrement vert ; il reprend ces jobs comme preuves, ou les a exécutés lui-même pour `j_my1abo2dnac6mg79k3`. Les audits RustSec et npm y ont été rejoués. **Ces exécutions portent sur les tests du dépôt, sur la révision source, sous Linux.** Elles ne valent ni résultat sur un artefact candidat, ni essai Windows réel, ni preuve d'absence d'autre chemin. Les essais TEST-xx restent à produire.

| Fonction | Preuve positive | Preuve de refus | Résultat | Manque identifié |
| --- | --- | --- | --- | --- |
| FS-01 | `apps/console/tests/integration/auth.spec.ts` : activation TOTP puis connexion en deux étapes | même fichier : mauvais mot de passe refusé, code TOTP faux refusé, session fermée après 5 codes faux ; `auth-hardening.spec.ts` : 4e tentative en 10 s refusée en 429 ; `member-admin.spec.ts` : TOTP exigé, tout est bloqué jusqu'à l'enrôlement ; `signup.spec.ts` : inscription sans invitation refusée | EXE-CI | MFA imposée à aucun rôle ; profil retenu (DS-05) non développé, récupération comprise (#68) |
| FS-02 | `crates/server-auth/src/verifier.rs` : `jeton_valide` ; `crates/server-api/tests/roles.rs` : `chaque_route_respecte_la_matrice_role_capacite` | `verifier.rs` : `signature_d_une_autre_cle_refusee`, `jeton_expire_refuse`, `mauvaise_audience_refusee`, `alg_none_refuse` ; `roles.rs` : `les_routes_de_l_instance_sont_reservees_a_son_administrateur` ; `crates/server-api/tests/acces.rs` : `sans_jeton_valide_tout_est_refuse_en_401` ; `auth.spec.ts` : un technicien ne change pas un rôle ; `member-admin.spec.ts` : un technicien n'agit sur aucun membre, appartenance désactivée sans accès ; `crates/server-relay/src/tests.rs` : `sans_jeton_neuf_a_l_echeance_la_jambe_du_navigateur_est_fermee`, `un_jeton_neuf_refuse_ferme_la_jambe_aussitot` | EXE-R, EXE-D, EXE-CI | Délai de révocation non mesuré de bout en bout (RES-08) |
| FS-03 | `crates/server-core/tests/c3_etancheite.rs` : `c3_une_machine_retiree_de_b_et_reenrolee_dans_a_laisse_son_historique_a_b` ; `c3-console.spec.ts` : membres de la seule organisation active | `c3_etancheite.rs` : `c3_l_organisation_a_ne_voit_ni_ne_modifie_aucune_ressource_de_b` ; `crates/server-api/tests/c3_http.rs` : `c3_http_l_organisation_a_n_atteint_aucune_ressource_de_b` ; `crates/server/tests/transfert_machine.rs` : `c4_le_transfert_refuse_une_machine_ou_un_groupe_d_une_autre_organisation` ; `c3_etancheite.rs` : `c3_une_machine_transferee_ne_recoit_plus_rien_de_son_ancienne_organisation` | EXE-D, EXE-CI | Cas manquants de #152 et #295 ajoutés depuis ([20](20-preuves-et-couverture.md), § 7) |
| FS-04 | `crates/protocol/src/handshake.rs` : `une_poignee_de_main_complete_se_verifie_des_deux_cotes` ; `crates/agent/src/tls.rs` : `le_verificateur_n_accepte_que_l_empreinte_epinglee` | `crates/agent/tests/connection.rs` : `un_certificat_different_de_l_epingle_est_refuse_sans_rien_envoyer`, `une_autre_cle_serveur_que_celle_enregistree_est_refusee`, `une_signature_serveur_invalide_est_refusee_a_l_enrolement` ; `handshake.rs` : `une_signature_rejouee_sur_une_autre_connexion_est_refusee`, `une_interception_tls_fait_echouer_la_signature` ; `crates/server-gateway/tests/handshake.rs` : `signature_invalide_interception_et_chemin_inconnu_refuses` | EXE-R, EXE-D | Rejeu refusé aussi de bout en bout depuis ([20](20-preuves-et-couverture.md), TEST-06) ; DPAPI réel non testé ; rotation absente (RES-09) |
| FS-05 | `crates/server-gateway/tests/handshake.rs` : `enrolement_puis_reconnexion_sans_jeton_et_audit_avec_ip_source` ; `crates/agent/tests/connection.rs` : `enrolement_complet_puis_jeton_efface` | `server-gateway/tests/handshake.rs` : `s5_jeton_expire_revoque_epuise_ou_inconnu_refuse` ; `crates/server-core/tests/db_parc.rs` : `s5_jeton_expire_revoque_ou_epuise_refuse`, `la_consommation_d_un_jeton_est_atomique` ; `crates/server-core/src/db_tests.rs` : `s11_le_jeton_est_stocke_hache` | EXE-R, EXE-D | Copies du jeton dans les fichiers d'installation (TEST-43) |
| FS-06 | `crates/server-relay/src/tests.rs` : `une_session_relaie_dans_les_deux_sens_puis_se_termine_proprement` ; `crates/server-api/tests/desktop.rs` : `les_trois_modes_de_consentement_du_groupe_arrivent_a_l_agent` ; `crates/agent-windows/src/desktop/consent.rs` : `les_trois_modes_du_groupe` | `server-relay/src/tests.rs` : `un_jeton_rejoue_ou_d_une_autre_session_est_refuse`, `un_spectateur_d_une_autre_organisation_ne_voit_pas_la_session`, `un_refus_de_l_agent_ferme_la_session_aussitot` ; `consent.rs` : `refus_et_silence_refusent_la_session` ; `crates/agent-windows/src/desktop/pipe.rs` : `le_nom_du_tube_est_propre_a_la_session_et_verifie` | EXE-R, EXE-D | Aucun test du PID ni de la DACL des tubes ; consentement testé sous Linux sans WTS (RES-06) |
| FS-07 | `crates/agent/tests/update.rs` : `un_nouvel_agent_qui_se_connecte_en_essai_est_bascule` | `update.rs` : `un_binaire_corrompu_est_refuse_et_l_ancien_reste_intact`, `un_nouvel_agent_qui_plante_en_essai_declenche_le_retour_arriere` ; `crates/agent/src/update/tests.rs` : `les_ordres_irrecevables_sont_refuses_avant_tout_telechargement`, `le_gardien_remet_l_ancien_binaire_quand_le_nouveau_ne_demarre_jamais` ; `crates/agent/src/update/fetch.rs` : `le_recepteur_refuse_un_octet_de_trop_et_repart_de_zero` | EXE-R | Ces tests portent sur la mise à jour automatique, à couper dans le profil visé (DS-03, DS-06) : **aucune preuve de coupure** (RES-17), **aucune preuve de refus de signature**, à l'installation (H-12) ou par l'agent ; aucun anti-retour de version |
| FS-08 | `crates/server-core/tests/db_parc.rs` : `s8_l_audit_est_ecrit_dans_la_transaction_de_l_action` ; `crates/server-api/tests/parc.rs` : `chaque_action_sensible_est_auditee_avec_acteur_cible_et_ip` | `crates/server-core/src/db_tests.rs` : `le_journal_d_audit_ne_se_modifie_pas` ; `crates/server-api/tests/journaux.rs` : `le_journal_security_exige_son_droit_et_sa_lecture_est_auditee` ; `auth.spec.ts` : action Better Auth sous usurpation auditée avec l'administrateur réel ; `console-securite.spec.ts` : échec d'audit d'une action d'instance signalé `AUDIT_WRITE_FAILED` | EXE-D, EXE-CI | Autre limite connue, détail en accès restreint ; échec d'écriture d'audit seulement journalisé hors administration d'instance ; export (#77) |
| FS-09 | `crates/server-core/src/ip.rs` : `une_ip_listee_passe_une_autre_est_refusee` ; `db_parc.rs` : `s14_liste_d_ip_par_organisation` ; `apps/console/tests/unit/server-lib.spec.ts` : valeurs par défaut | `ip.rs` : `s14_un_xff_forge_pointant_une_ip_listee_est_rejete`, `un_client_direct_qui_forge_x_forwarded_for_est_ignore` ; `crates/server-api/tests/acces.rs` : `s14_une_ip_non_listee_avec_un_x_forwarded_for_forge_est_rejetee` ; `server-lib.spec.ts` : secret court ou variable manquante refusés ; `crates/agent-windows/src/sddl.rs` : `un_repertoire_prepare_par_un_utilisateur_est_refuse_avec_la_marche_a_suivre` ; `crates/server-gateway/tests/proxy_protocol.rs` : `proxy_de_confiance_sans_en_tete_connexion_refusee` ; `security-headers.spec.ts` : en-têtes posés par Nitro et Caddy | EXE-R, EXE-D, EXE-CU | CSP sans `script-src` (RES-11) ; rôles SQL éprouvés par `test-roles.sh`, hors `seve test` ; IPv6 réel |
| FS-10 | `deploy/backup/tests/run.sh` : signature valide acceptée ; restauration complète sur pile vierge | `run.sh` : manifeste altéré, re-signé par l'attaquant, autre clé, octet altéré, signature absente, date signée trop ancienne ou incohérente, images non confirmées : refus | EXE-B | Dernière sauvegarde non prouvée (RES-13) |
| FS-11 | `crates/protocol/src/codec.rs` : `un_message_fait_l_aller_retour_dans_son_enveloppe` | `codec.rs` : `une_trame_trop_grande_est_refusee_avant_analyse`, `une_trame_illisible_est_une_erreur` ; `crates/server-relay/src/leg.rs` : `une_trame_plus_grande_que_la_limite_est_refusee` ; `crates/server/src/operator.rs` : `une_connexion_lente_sur_les_en_tetes_est_coupee`, `une_requete_ordinaire_trop_longue_recoit_408` ; `crates/server-gateway/tests/admission.rs` : `une_trame_d_un_mebioctet_avant_l_authentification_est_refusee`, `le_plafond_des_connexions_en_cours_d_admission_est_tenu_puis_libere` ; `bornes_session.rs` : `des_trames_illisibles_en_rafale_coupent_la_session` | EXE-R, EXE-D | Bornes par session (#284) ; charge (#73) |
| FS-12 (conditionnelle) | `apps/console/tests/integration/mcp-oauth.spec.ts` : portée `rmm:actions` portée par le jeton ; `crates/server-api/tests/ai_desktop.rs` : `session_validee_capture_clic_frappe_puis_arret_par_la_personne` | `mcp-oauth.spec.ts` : mauvais `code_verifier`, URL de retour non inscrite, compte banni, client révoqué ; `crates/server-auth/src/mcp.rs` : `client_oauth_absent_vide_ou_incoherent_refuse` ; `crates/server-api/tests/mcp.rs` : `sans_jeton_mcp_valide_la_reponse_est_401_avec_la_decouverte_oauth`, `une_demande_d_action_est_liee_au_client_oauth_qui_l_a_proposee` ; `ai_desktop.rs` : `une_session_validee_n_est_pilotee_que_par_le_client_oauth_qui_l_a_proposee` ; `crates/server-core/tests/db_ai_actions.rs` : `une_demande_n_est_visible_que_du_client_oauth_qui_l_a_proposee` | EXE-R, EXE-D, EXE-CI | Second facteur à la validation (DS-05, non développé, #68) ; jeton multi-organisations (#293) ; hors profil |

| Fonction ou option désactivée | Preuve de refus | Résultat | Manque |
| --- | --- | --- | --- |
| Fonctionnalités d'organisation | `crates/server-api/tests/fonctionnalites.rs` : `une_fonctionnalite_coupee_est_refusee_a_tous_les_roles_et_rallumable`, `couper_le_terminal_ferme_les_sessions_ouvertes_de_l_organisation` ; `ai_desktop.rs` : `le_reglage_coupe_ferme_la_session_et_une_seconde_session_sur_la_machine_est_refusee` | EXE-D | Fermeture du bureau et des fichiers codée, sans test dédié identifié ; passages en file (#311) |
| Stripe | `apps/console/tests/integration/billing.spec.ts` : aucune route de facturation, webhook compris ; `crates/server-api/tests/usage_facturable.rs` : `en_auto_hebergement_la_route_n_existe_pas` | EXE-CI, EXE-D | — |
| Inscription libre | `apps/console/tests/integration/signup.spec.ts` : fermée, toutes les routes en 404 sans courriel ; `apps/console/tests/unit/signup.spec.ts` : refusée au démarrage hors mode hébergé | EXE-CI, EXE-CU | Exclusion non confirmée (RES-15) |
| Feedback Hub | `apps/console/tests/unit/feedback.spec.ts` : désactivé sans variable | EXE-CU | — |
| MCP et OAuth | `apps/console/tests/integration/console-securite.spec.ts` : MCP coupé, inscription anonyme, autorisation, jeton et découverte en 404 | EXE-CI | Absence de `/mcp` sur `rmm-server` non testée ; preuve sur artefact (RES-07, TEST-26) |
| Formulaires du site | `apps/console/tests/unit/lead.spec.ts` : sans configuration, 503 sans appel | EXE-CU | Exclus du profil (DS-04) ; retrait des routes à développer, preuve à produire |
| Onboarding et signature | `apps/console/tests/integration/onboarding.spec.ts` : signature inactive, 404 et aucune requête vers le prestataire | EXE-CI | Exclus du profil (DS-04) ; retrait des routes à développer, preuve à produire |
| Configuration du profil (options hors profil, liste d'IP, images, ports) | `deploy/tests/run.sh` : règles du guide 06 §8, faux Docker ; [recette de l'éditeur](../../recette/installation-profil-cspn.md) sur VM jetable | — | Signale sans empêcher le démarrage ; ne prouve pas la fermeture des routes (RES-07) ; TEST-01/16/26 à produire |
| Pages publiques Android | `crates/server-api/tests/pages_telechargement.rs` | EXE-D | Exclues du profil (DS-04) ; routes et exemptions encore montées |
| Mise à jour automatique de l'agent | `crates/server-core/tests/db_mises_a_jour.rs` : `un_agent_sans_auto_mise_a_jour_est_ecarte_de_la_campagne` | EXE-D | Aucun réglage ne coupe la fonction dans l'agent Windows et les routes restent montées. À produire après développement (DS-06, RES-17) : capacité non annoncée, ordre refusé sans téléchargement, routes en 404, campagne antérieure sans envoi |
| Agents autres que Windows x86_64 | Aucune | — | Refus à la connexion à développer (DS-04, #65), puis TEST-27 |
| Accès antérieurs à l'activation du profil | Aucune | — | Jetons OAuth marqués invalides, sessions des opérateurs fermées, sortie tracée : à développer (DS-04, #65), puis TEST-26 |

FS-12 reste conditionnelle : si elle est exclue, le test de désactivation et de non-interférence demeure nécessaire. La résistance au serveur lui-même et la non-exportabilité matérielle des clés ne sont pas des propriétés de FS-04 ni de FS-09.

## 6. Traçabilité de tous les essais TEST-01 à TEST-46

Chaque ligne porte le même statut : **DYN à produire**. Les tests existants, les manques et les tickets bloquants de chaque essai sont dans [20](20-preuves-et-couverture.md). Les intitulés complets, préconditions et attendus restent dans 08 ; ce tableau ajoute les exigences et tickets responsables.

| Test | Exigences produit / fourniture | Fonctions / menaces | Issues de suivi | Preuve DYN |
| --- | --- | --- | --- | --- |
| TEST-01 | CER-P-02 §4.1.1.2 ; S13 | FS-09 ; T-11 | [#36][i36], [#71][i71], [#79][i79] | À produire |
| TEST-02 | ST5 ; S6 | FS-07 ; T-05 | [#39][i39], [#75][i75] | À produire |
| TEST-03 | S5 ; C4 | FS-05 ; T-03 | [#67][i67], [#70][i70], [#78][i78] | À produire |
| TEST-04 | S5 ; C3/C4 | FS-03/05 ; T-02/03 | [#70][i70], [#78][i78] | À produire |
| TEST-05 | S3 | FS-04 ; T-03 | [#64][i64], [#70][i70] | À produire |
| TEST-06 | S3/S4 | FS-04 ; T-03 | [#64][i64], [#70][i70] | À produire |
| TEST-07 | S4/S11 ; hôte §4.6.2 | FS-04/09 ; T-06/10 | [#16][i16], [#64][i64], [#70][i70] | À produire |
| TEST-08 | S10 ; profil décidé | FS-01/09 ; T-01 | [#8][i8], [#23][i23], [#68][i68] | À produire |
| TEST-09 | S10 ; profil décidé | FS-01/02/12 ; T-01/09 | [#49][i49], [#68][i68] | À produire |
| TEST-10 | S7/S10 ; C1/C2 | FS-02/03 ; T-02 | [#21][i21], [#25][i25], [#68][i68], [#78][i78] | À produire |
| TEST-11 | S7 ; C1/C2/C3/C5 | FS-03 ; T-02 | [#19][i19], [#78][i78], [#82][i82] | À produire |
| TEST-12 | S7/S8 ; C4 | FS-03/08 ; T-02/04/07 | [#2][i2], [#18][i18], [#67][i67] | À produire |
| TEST-13 | S10 ; spécification de révocation | FS-02/06 ; T-04 | [#17][i17], [#18][i18], [#57][i57], [#67][i67] | À produire |
| TEST-14 | S5/S7 ; C4 | FS-02/05 ; T-03/04 | [#17][i17], [#18][i18], [#67][i67] | À produire |
| TEST-15 | S14 | FS-09 ; T-01/02/11 | [#9][i9], [#33][i33], [#71][i71] | À produire |
| TEST-16 | S1/S14 ; ST21/22 | FS-04/09 ; T-03/11 | [#36][i36], [#63][i63], [#71][i71], [#78][i78] | À produire |
| TEST-17 | S9 | FS-06/08 ; T-04/09 | [#28][i28], [#49][i49], [#72][i72] | À produire |
| TEST-18 | S9/S10 ; arrêt et révocation | FS-02/06 ; T-04/09 | [#57][i57], [#65][i65], [#67][i67] | À produire |
| TEST-19 | S8 ; intégrité des opérations | FS-06/08/11 ; T-06/07/08 | [#7][i7], [#11][i11], [#29][i29], [#73][i73], [#77][i77] | À produire |
| TEST-20 | S2 ; hôte §4.6.2 | FS-06 ; T-06 | [#13][i13], [#14][i14], [#73][i73], [#82][i82] | À produire |
| TEST-21 | S6 | FS-07 ; T-05 | [#39][i39], [#75][i75] | À produire |
| TEST-22 | S6 | FS-07 ; T-05/11 | [#75][i75], [#79][i79] | À produire |
| TEST-23 | S6 ; politique de fraîcheur | FS-07 ; T-05 | [#39][i39], [#75][i75], [#76][i76] | À produire |
| TEST-24 | S10 ; contrôle IA conditionnel | FS-02/12 ; T-04/09 | [#66][i66] | À produire |
| TEST-25 | S9/S10 ; contrôle IA conditionnel | FS-06/12 ; T-09 | [#49][i49], [#62][i62], [#65][i65], [#68][i68] | À produire |
| TEST-26 | ST23 ; exclusion MCP/IA | FS-02/12 ; T-04/09/11 | [#56][i56], [#57][i57], [#65][i65] | À produire |
| TEST-27 | ST23 ; autres exclusions | FS-09 ; T-01/10/11 | [#27][i27], [#53][i53], [#59][i59], [#65][i65] | À produire |
| TEST-28 | S8 ; C4/C5 | FS-08 ; T-07 | [#6][i6], [#7][i7], [#24][i24], [#26][i26], [#28][i28], [#29][i29], [#32][i32], [#48][i48], [#58][i58], [#77][i77] | À produire |
| TEST-29 | S8 ; continuité des traces | FS-08/11 ; T-07/08 | [#22][i22], [#24][i24], [#31][i31], [#77][i77] | À produire |
| TEST-30 | S8 ; C5 | FS-08 ; T-07 | [#30][i30], [#77][i77], [#82][i82] | À produire |
| TEST-31 | S8 ; limites de ressources | FS-08/11 ; T-07/08 | [#51][i51], [#55][i55], [#73][i73], [#77][i77] | À produire |
| TEST-32 | CER-P-02 §4.6 ; bornage | FS-11 ; T-08 | [#3][i3], [#4][i4], [#5][i5], [#31][i31], [#59][i59], [#73][i73] | À produire |
| TEST-33 | CER-P-02 §4.6 ; hôte | FS-06/11/12 ; T-06/08 | [#15][i15], [#54][i54], [#73][i73] | À produire |
| TEST-34 | Spécification crypto | FS-01/02/09 ; T-01/04 | [#64][i64], [#69][i69] | À produire |
| TEST-35 | S11 | FS-09 ; T-10 | [#37][i37], [#38][i38], [#71][i71], [#75][i75] | À produire |
| TEST-36 | S6/S11/S12 ; livraison | FS-07/09 ; T-05/10 | [#10][i10], [#12][i12], [#40][i40], [#50][i50], [#75][i75] | À produire |
| TEST-37 | S12 ; ST11 | FS-07/09/11 ; T-05/08/10 | [#41][i41], [#74][i74], [#80][i80] | À produire |
| TEST-38 | S11 ; exploitation | FS-10 ; T-10 | [#64][i64], [#79][i79] | À produire |
| TEST-39 | Intégrité/fraîcheur de reprise | FS-10 ; T-05/10 | [#34][i34], [#35][i35], [#79][i79] | À produire |
| TEST-40 | CER-P-02 §4.1.1.2 ; restauration | FS-09/10 ; T-10/11 | [#71][i71], [#72][i72], [#79][i79] | À produire |
| TEST-41 | S4/S5/S11 ; maintenance | FS-04/05/09/10 ; T-03/10 | [#69][i69], [#70][i70], [#79][i79], [#80][i80] | À produire |
| TEST-42 | S8 ; instructions exécutées | FS-06/07/08 ; T-05/07 | [#58][i58], [#77][i77], [#82][i82] | À produire |
| TEST-43 | S11 ; traces | FS-08/09 ; T-01/10 | [#20][i20], [#59][i59], [#77][i77] | À produire |
| TEST-44 | ST9 ; portée des variantes | FS-04/06/09/11 ; T-03/06/08/11 | [#44][i44], [#46][i46], [#47][i47], [#52][i52], [#60][i60], [#62][i62], [#78][i78] | À produire |
| TEST-45 | ST2 ; CER-P-02 §4.1.1.2 | FS-09 ; T-11 | [#71][i71], [#72][i72], [#79][i79] | À produire |
| TEST-46 | ST1/5/11 ; S13 ; remise | Toutes FS/T retenues | [#62][i62], [#63][i63], [#75][i75], [#78][i78], [#81][i81], [#83][i83] | À produire |

Les essais des variantes exclues peuvent servir à établir une limite de périmètre ou à traiter un code partagé. Leur présence dans ce plan ne signifie pas que ces variantes seront certifiées. Les bugs fonctionnels Android #46/#47 ne sont à considérer dans TEST-44 que si ce parcours est retenu ou intervient dans une dépendance du candidat.

## 7. Correspondance exacte des nouvelles issues

Les identifiants stables et numéros proviennent des créations effectuées pour l'épopée [#61][i61]. Ce tableau ne remplace pas le détail des travaux, dépendances et critères d'acceptation de chaque issue.

| Identifiant | Issue | Résultat suivi | Pièces principales |
| --- | --- | --- | --- |
| DOS-01 | [#62][i62] | Périmètre, éligibilité et référentiel | 01, 02, 12, 16 |
| DOS-02 | [#63][i63] | Cible et traçabilité | 02, 05, 09 |
| DOS-03 | [#64][i64] | Fournitures cryptographiques | 04, 13 |
| DOS-17 | [#65][i65] | Désactivation effective des exclusions | 02, 03, 06 |
| CS-01 | [#66][i66] | Identité du client OAuth approuvé | 02, 07, 08 |
| CS-02 | [#67][i67] | Révocation des droits et sessions | 02, 07, 08 |
| CS-03 | [#68][i68] | Authentification privilégiée | 02, 04, 07, 08 |
| CS-04 | [#69][i69] | Rotation et révocation JWKS | 04, 08, 11 |
| AG-CRYPTO-01 | [#70][i70] | Identités et épingles agents | 04, 07, 08, 11 |
| DOS-04 | [#71][i71] | Installation sûre | 06, 13 |
| DOS-05 | [#72][i72] | Administration et secours | 07, 11 |
| DOS-07 | [#73][i73] | Entrées hostiles et ressources | 05, 08 |
| DOS-09 | [#74][i74] | Dépendances et SBOM par cible | 10, 13 |
| DOS-10 | [#75][i75] | Provenance et paquet candidat | 10, 13 |
| DOS-13 | [#76][i76] | Alignement des garanties publiées | 02, 04, guides, CDC |
| DOS-15 | [#77][i77] | Intégrité et export des traces | 03, 07, 08 |
| DOS-06 | [#78][i78] | Campagnes et preuves | 08, 09 |
| DOS-08 | [#79][i79] | Recette installation/reprise par tiers | 06, 07, 08 |
| DOS-11 | [#80][i80] | Vulnérabilités et continuité | 11 |
| DOS-12 | [#81][i81] | Demande, devis et financement | 12 |
| DOS-14 | [#82][i82] | Revalidation des campagnes antérieures | 08, 14 |
| DOS-16 | [#83][i83] | Remise et suivi indépendant | 13, 15 |

## 8. Mise à jour et condition de clôture

Pour chaque résultat obtenu, remplacer « à produire » dans la fiche d'essai par une référence de preuve ; conserver le statut de la matrice tant que toutes les pièces nécessaires ne sont pas relues. La preuve inclut au minimum : identifiant du test, version de la fiche, commit, artefacts et leurs empreintes, configuration, date, exécutant, attendu/observé et verdict. Les captures et journaux doivent être expurgés des secrets.

Une correction se clôture lorsque son mainteneur et le responsable sécurité ont relié l'issue au diff, au test avant/après, à la livraison corrigée et à l'impact documentaire. La fermeture d'une issue ancienne impose une relecture du code actuel : le cas de la rétention du journal #30 doit notamment être vérifié avant de reconduire une conclusion historique.

Avant remise au CESTI, contrôler l'absence de fonction revendiquée sans preuve, de test sans exigence ou risque motivé, de composant sans version et d'exclusion sans décision. Les résultats bloqués sont visibles et les décisions de risque sont attribuées. Une revue de delta est nécessaire si le SHA ou un digest change. Les preuves du CESTI, son RTE et la décision ANSSI sont ensuite référencés séparément ; aucune somme de tests internes ne les remplace.

## Sources

- [Référentiel et versions 01](01-referentiel-et-livrables.md), [cible 02](02-cible-de-securite.md), [plan de tests 08](08-plan-evaluation-et-recette.md), [registre des issues 14](14-registre-issues.md).
- [CDC](../../CDC.md), §7.1 et §7.5, au commit de référence.
- [NOTE-09 v1.0][NOTE09] et [CER-P-02 v5.0][CER02], consultés le 4 décembre 2026 ; consolidation de CER-P-01 v7.0 requise par #62.

[NOTE09]: https://cyber.gouv.fr/sites/default/files/document/ANSSI-CSPN-NOTE-09%20Contenu%20et%20structure%20de%20la%20cible%20de%20s%C3%A9curit%C3%A9%20CSPN_v1.0.pdf
[CER02]: https://cyber.gouv.fr/sites/default/files/document/ANSSI-CSPN-CER-P-02%20Criteres_pour_evaluation_en_vue_d%27une_CSPN_v5.0.pdf
[i1]: https://github.com/pulsemyit/Palmi/issues/1
[i2]: https://github.com/pulsemyit/Palmi/issues/2
[i3]: https://github.com/pulsemyit/Palmi/issues/3
[i4]: https://github.com/pulsemyit/Palmi/issues/4
[i5]: https://github.com/pulsemyit/Palmi/issues/5
[i6]: https://github.com/pulsemyit/Palmi/issues/6
[i7]: https://github.com/pulsemyit/Palmi/issues/7
[i8]: https://github.com/pulsemyit/Palmi/issues/8
[i9]: https://github.com/pulsemyit/Palmi/issues/9
[i10]: https://github.com/pulsemyit/Palmi/issues/10
[i11]: https://github.com/pulsemyit/Palmi/issues/11
[i12]: https://github.com/pulsemyit/Palmi/issues/12
[i13]: https://github.com/pulsemyit/Palmi/issues/13
[i14]: https://github.com/pulsemyit/Palmi/issues/14
[i15]: https://github.com/pulsemyit/Palmi/issues/15
[i16]: https://github.com/pulsemyit/Palmi/issues/16
[i17]: https://github.com/pulsemyit/Palmi/issues/17
[i18]: https://github.com/pulsemyit/Palmi/issues/18
[i19]: https://github.com/pulsemyit/Palmi/issues/19
[i20]: https://github.com/pulsemyit/Palmi/issues/20
[i21]: https://github.com/pulsemyit/Palmi/issues/21
[i22]: https://github.com/pulsemyit/Palmi/issues/22
[i23]: https://github.com/pulsemyit/Palmi/issues/23
[i24]: https://github.com/pulsemyit/Palmi/issues/24
[i25]: https://github.com/pulsemyit/Palmi/issues/25
[i26]: https://github.com/pulsemyit/Palmi/issues/26
[i27]: https://github.com/pulsemyit/Palmi/issues/27
[i28]: https://github.com/pulsemyit/Palmi/issues/28
[i29]: https://github.com/pulsemyit/Palmi/issues/29
[i30]: https://github.com/pulsemyit/Palmi/issues/30
[i31]: https://github.com/pulsemyit/Palmi/issues/31
[i32]: https://github.com/pulsemyit/Palmi/issues/32
[i33]: https://github.com/pulsemyit/Palmi/issues/33
[i34]: https://github.com/pulsemyit/Palmi/issues/34
[i35]: https://github.com/pulsemyit/Palmi/issues/35
[i36]: https://github.com/pulsemyit/Palmi/issues/36
[i37]: https://github.com/pulsemyit/Palmi/issues/37
[i38]: https://github.com/pulsemyit/Palmi/issues/38
[i39]: https://github.com/pulsemyit/Palmi/issues/39
[i40]: https://github.com/pulsemyit/Palmi/issues/40
[i41]: https://github.com/pulsemyit/Palmi/issues/41
[i44]: https://github.com/pulsemyit/Palmi/issues/44
[i46]: https://github.com/pulsemyit/Palmi/issues/46
[i47]: https://github.com/pulsemyit/Palmi/issues/47
[i48]: https://github.com/pulsemyit/Palmi/issues/48
[i49]: https://github.com/pulsemyit/Palmi/issues/49
[i50]: https://github.com/pulsemyit/Palmi/issues/50
[i51]: https://github.com/pulsemyit/Palmi/issues/51
[i52]: https://github.com/pulsemyit/Palmi/issues/52
[i53]: https://github.com/pulsemyit/Palmi/issues/53
[i54]: https://github.com/pulsemyit/Palmi/issues/54
[i55]: https://github.com/pulsemyit/Palmi/issues/55
[i56]: https://github.com/pulsemyit/Palmi/issues/56
[i57]: https://github.com/pulsemyit/Palmi/issues/57
[i58]: https://github.com/pulsemyit/Palmi/issues/58
[i59]: https://github.com/pulsemyit/Palmi/issues/59
[i60]: https://github.com/pulsemyit/Palmi/issues/60
[i61]: https://github.com/pulsemyit/Palmi/issues/61
[i62]: https://github.com/pulsemyit/Palmi/issues/62
[i63]: https://github.com/pulsemyit/Palmi/issues/63
[i64]: https://github.com/pulsemyit/Palmi/issues/64
[i65]: https://github.com/pulsemyit/Palmi/issues/65
[i66]: https://github.com/pulsemyit/Palmi/issues/66
[i67]: https://github.com/pulsemyit/Palmi/issues/67
[i68]: https://github.com/pulsemyit/Palmi/issues/68
[i69]: https://github.com/pulsemyit/Palmi/issues/69
[i70]: https://github.com/pulsemyit/Palmi/issues/70
[i71]: https://github.com/pulsemyit/Palmi/issues/71
[i72]: https://github.com/pulsemyit/Palmi/issues/72
[i73]: https://github.com/pulsemyit/Palmi/issues/73
[i74]: https://github.com/pulsemyit/Palmi/issues/74
[i75]: https://github.com/pulsemyit/Palmi/issues/75
[i76]: https://github.com/pulsemyit/Palmi/issues/76
[i77]: https://github.com/pulsemyit/Palmi/issues/77
[i78]: https://github.com/pulsemyit/Palmi/issues/78
[i79]: https://github.com/pulsemyit/Palmi/issues/79
[i80]: https://github.com/pulsemyit/Palmi/issues/80
[i81]: https://github.com/pulsemyit/Palmi/issues/81
[i82]: https://github.com/pulsemyit/Palmi/issues/82
[i83]: https://github.com/pulsemyit/Palmi/issues/83
