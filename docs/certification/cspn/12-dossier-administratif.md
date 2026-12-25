# Demande officielle, consultation des laboratoires et financement

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-ADM-001 |
| Révision / date | 0.2 — 25 décembre 2026 (DOS-12 / #81) ; révision 0.1 du 4 décembre 2026 |
| État | Préparation non signée. **Aucune demande envoyée, aucun laboratoire contacté, aucun devis reçu, aucun engagement pris** |
| Cible de référence | [02](02-cible-de-securite.md), RMM-CSPN-ST-001 révision 0.2 du 24 décembre 2026, qui décrit la version 0.17.20 ; projet non approuvé |
| Dépend de | [#62](https://github.com/pulsemyit/Palmi/issues/62) périmètre, [#63](https://github.com/pulsemyit/Palmi/issues/63) cible, [#75](https://github.com/pulsemyit/Palmi/issues/75) paquet de livraison, [#80](https://github.com/pulsemyit/Palmi/issues/80) vulnérabilités et maintenance. **#75 et #80 ne sont pas terminées** |

Ce document prépare trois démarches distinctes : la demande de certification au Centre de certification national (CCN) de l'ANSSI, la consultation des laboratoires (CESTI) et la piste de financement open source. Il ne remplace pas le formulaire officiel.

**Règle de confidentialité.** Ce dépôt est public. N'y figurent ni coordonnées personnelles, ni pièce ou donnée juridique non publique, ni budget, ni offre reçue, ni comparaison de laboratoires. Le lieu où les garder est à décider (ADM-11). Un champ « à renseigner » se remplit là-bas, pas ici.

## 1. Ce que l'éditeur doit fournir ou décider

| Sujet | À fournir ou décider | État |
| --- | --- | --- |
| Personnes morales | Commanditaire, concepteur, titulaire du futur certificat | À renseigner. Les [mentions légales publiques](../../../apps/landing/juridique/mentions-legales.html) désignent PULSE MYIT comme éditeur ; le [`NOTICE`](../../../NOTICE) écrit « Aidalinfo / Pulse myIT ». Dire laquelle détient les droits, laquelle signe et laquelle paie |
| Droits sur le code | Titularité des contributions de chaque société et de chaque personne | À vérifier. [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) règle la licence des contributions, pas leur cession |
| Adresses | Siège, facturation, adresse de livraison du laboratoire s'il y en a une | À renseigner hors du dépôt |
| Pouvoirs de signature | Signataire, qualité, délégation écrite si ce n'est pas le représentant légal | À renseigner hors du dépôt |
| Contacts | Responsable de la démarche, responsable sécurité, référent technique, responsable de la maintenance, un suppléant pour chacun | À nommer |
| Nom du produit | Désignation commerciale exacte (D-04) : « PALMI » dans le dépôt, « Pulse RMM » dans l'agent Windows et l'application Android | À décider avant le formulaire |
| Laboratoires à consulter | Au moins deux, dans la liste du § 4 | À décider |
| Budget | Plafond, année, part préparation / évaluation / reprises | À décider, hors du dépôt |
| Financement | Se présenter ou non au programme open source (§ 7) | À décider |
| Rangement | Lieu des pièces légales, devis et échanges | À décider (ADM-11) |

## 2. Produit et périmètre présentés

| Champ | Valeur de préparation |
| --- | --- |
| Produit | PALMI, nom de code PROJET-RMM ; désignation commerciale à confirmer (D-04) |
| Nature | Administration et prise en main à distance de parcs informatiques : bureau distant, terminal, scripts, fichiers, paquets et correctifs, inventaire, journaux Windows |
| Licence et code | AGPL-3.0-only ; <https://github.com/pulsemyit/Palmi>, **public** au 25 décembre 2026 |
| Évalué | Console, serveur `rmm-server`, Caddy et PostgreSQL livrés, configuration, outils d'exploitation, **agent Windows x86_64 seul** |
| Mode | **Auto-hébergement seul**, pile Compose sur hôte Linux amd64 |
| Exclu | **MCP, OAuth des clients MCP et actions IA** ; agents Windows aarch64, Linux, macOS et Android ; Stripe, Feedback Hub, pages publiques Android et fonctions de l'offre hébergée |
| Version candidate | **Aucune.** Le [manifeste](13-manifeste-evaluation.json) est vide sur ce point |

**Origine et réserves de ces choix.** Le détail fait foi dans les documents [16](16-perimetre-et-applicabilite.md) § 6 et [02](02-cible-de-securite.md) § 6.

| Choix | Origine | Ce qui reste ouvert |
| --- | --- | --- |
| Étendue restreinte, IA et Stripe exclus (D-01 A) ; Windows x86_64 seul (D-03) ; auto-hébergement seul (D-05) | Délégation : « réponse de l'agent local, pas un accord humain » | Décision écrite de l'éditeur ; avis du CESTI et du CCN |
| Caddy et PostgreSQL dans le produit (DS-01, DS-02) ; mise à jour automatique de l'agent hors du profil (DS-03) | Délégation, même mention | Idem ; questions Q-04 et Q-06 |
| Seuls agents Windows x86_64 admis, fonctions de l'offre hébergée exclues, mécanisme `RMM_PROFILE=cspn` (DS-04) | Réponses de l'humain, 24 décembre 2026 | **Profil non développé** : aucune exclusion n'est prouvée ([#65](https://github.com/pulsemyit/Palmi/issues/65)) |
| Second facteur imposé (DS-05) ; double coupure de la mise à jour automatique (DS-06) | Réponses de l'humain, 24 décembre 2026 | Non développé ([#68](https://github.com/pulsemyit/Palmi/issues/68), [#63](https://github.com/pulsemyit/Palmi/issues/63)) |
| Exclusion de l'inscription libre | Proposée | **Non confirmée** (RES-15) |
| Accès du laboratoire au « dépôt privé » (D-06) | Délégation, 17 décembre 2026 | **Prémisse dépassée** : le dépôt est public. L'accès à organiser ne porte plus que sur les pièces à diffusion restreinte |

**Produits déjà certifiés dans la même catégorie.** Le [catalogue officiel][VISAS] en compte au moins deux qui associent un serveur et des agents sur un parc, dans « Administration et supervision de la sécurité » :

- [WAPT Enterprise][WAPT] (ANSSI-CSPN-2026/12) déploie des logiciels sur un parc. Sa [cible publique][WAPTC] liste des fonctions désactivées par configuration et demande à l'évaluation de confirmer qu'un attaquant ne peut pas les réactiver. C'est l'approche visée ici par `RMM_PROFILE=cspn`.
- [Tanium][TANIUM] (ANSSI-CSPN-2025/04) inventorie un parc, y déploie des logiciels et y agit directement.

Ils rendent la question de recevabilité raisonnable, sans y répondre : leur présentation ne cite ni bureau distant, ni terminal.

## 3. Demande officielle

| Point | Constat au 25 décembre 2026 | Source |
| --- | --- | --- |
| Formulaire courant | **ANSSI-CSPN-CER-F-01, « Dossier d'évaluation / Application Form CSPN », V14.8**, format DOCX | [Catalogue CSPN][CAT], texte indexé ; la [copie du 19 avril 2026][CAT-A] affichait encore V14.7 |
| Corps du formulaire | **Non obtenu**, en V14.8 comme en V14.7. Ses rubriques, engagements et signataires ne sont donc pas décrits ici | Site fermé aux lectures automatisées ; aucune copie archivée trouvée |
| Procédure courante | **ANSSI-CSPN-CER-P-01 V7.0 du 12 mai 2026** ; texte **non obtenu** | Lien direct dans la [FAQ, copie du 7 décembre 2026][FAQ-A] ; date dans l'annexe B du rapport [2026/18][PARSEC] |
| Dépôt | Par courriel au CCN, `certification@ssi.gouv.fr`, objet « [Nouvelle demande d'évaluation] », avec le formulaire complété et la documentation requise | [Suivre les travaux en cours, copie du 11 juillet 2026][SUIVRE-A] |
| Pièces sensibles | Par courrier, ou chiffrées par un moyen convenu avec l'ANSSI | Même page |
| Coût | Service du CCN gratuit ; prix de l'évaluation fixé au contrat avec le CESTI | [FAQ][FAQ-A] |
| Validité | Trois ans au plus, pour une version. Certificat archivé si le fabricant ne tient pas ses obligations, notamment sur les vulnérabilités | [FAQ][FAQ-A] |
| IA | Pas de certification d'un produit dont la sécurité repose sur l'IA ; une intégration fonctionnelle d'IA se valide avec le CCN | [FAQ][FAQ-A] |
| Délai, charge en jours | **Non trouvés** dans les pages lues. À demander au laboratoire et au CCN | — |

**À faire par une personne, dans un navigateur, avant tout envoi :** ouvrir le [catalogue][CAT], vérifier que V14.8 est toujours la version affichée, télécharger CER-F-01 et CER-P-01, enregistrer leur taille et leur empreinte, puis compléter ce document si le formulaire demande autre chose.

## 4. Laboratoires agréés

Liste de la [page officielle des centres CSPN][CESTI], lue dans sa [copie du 14 juillet 2026][CESTI-A]. Elle compte dix centres, nombre que la FAQ cite encore dans sa copie du 7 décembre 2026. Les contacts sont sur la page officielle.

Domaines utiles au périmètre du § 2 : **logiciel, web et cryptographie**, à faire confirmer par le CCN.

| Centre | Ville | Logiciel | Web | Cryptographie |
| --- | --- | --- | --- | --- |
| ALMOND (AMOSSYS) | Rennes | Valide | Valide | Valide |
| LEXFO | Paris | Valide | Valide | Valide |
| OPPIDA | Paris | Valide | Valide | Valide |
| QUARKSLAB | Paris | Valide | Valide | Valide |
| SYNACKTIV | Paris | Valide | Valide | Valide |
| THALES/CNES | Labège | Valide | Valide | Valide |
| ACCEIS | Rennes | Valide | Valide | Non : association à prévoir |
| SERMA SAFETY & SECURITY | Pessac | En cours d'agrément | En cours d'agrément | Valide |
| CEA-LETI | Grenoble | Non | Non | Valide |
| EDSI | Cesson-Sévigné | Non | Non | Valide |

**Écart à lever.** Le texte de la page indexé au 25 décembre 2026 cite aussi SGS Brightsight France (Meyreuil), pour des domaines matériels et cryptographiques, et des états différents pour certains centres, dont SERMA. La page en ligne n'a pas pu être lue. La liste et les domaines sont donc **à revérifier le jour de la consultation**. La page n'affiche aucune date de fin d'agrément : la demander à chaque laboratoire.

## 5. Demande de devis

### 5.1 Dossier remis à chaque laboratoire

Le même dossier va à chaque laboratoire. Un devis sans ces références n'est pas comparable.

| Élément | Valeur à inscrire le jour de l'envoi |
| --- | --- |
| Cible | Référence RMM-CSPN-ST-001, révision, date et empreinte SHA-256 lue dans le [manifeste](13-manifeste-evaluation.json) |
| Version décrite et version candidate | Deux champs distincts ; « non gelée » tant que [#83](https://github.com/pulsemyit/Palmi/issues/83) n'a pas désigné de candidat |
| Bordereau | § 8, avec l'état réel de chaque pièce à cette date |
| Questions | § 6 ci-dessous, Q-01 à Q-10 du document [16](16-perimetre-et-applicabilite.md) § 8, et les douze questions du document [04](04-mecanismes-cryptographiques.md) § 12 |
| Date limite de réponse, contact | À renseigner hors du dépôt |

Tant qu'aucun candidat n'est gelé, demander une **estimation de cadrage** et ses hypothèses. Le **devis ferme** se demande sur la révision de cible gelée : c'est lui, et non l'estimation, qui satisfait au critère de #81.

### 5.2 Lignes de prix séparées

| ID | Ligne | Ce que l'offre doit préciser |
| --- | --- | --- |
| DV-01 | Cadrage et recevabilité | Travaux inclus, échanges avec le CCN, livrable, ce qui reste dû si le CCN refuse |
| DV-02 | Évaluation du périmètre de base | Charge par activité (cible, installation, documentation, conformité, résistance) et par composant : console, serveur, agent Windows. **Caddy et PostgreSQL sur une sous-ligne à part** (Q-04) |
| DV-03 | Cryptographie | Analyse selon CRY-P-01 et PG-083, générateur d'aléa compris ; mécanismes retenus, code à fournir, sous-traitance éventuelle |
| DV-04 | Préparation ou pré-évaluation | Contenu, équipe, et **effet écrit sur le droit d'évaluer ensuite** (§ 6.2). Jamais fondue dans DV-02 |
| DV-05 | Nouveaux essais | Prix d'un contre-essai après correctif, nombre inclus, seuil où il devient une nouvelle évaluation, reprise de l'analyse cryptographique |
| DV-06 | Variantes, en options indépendantes | Windows aarch64 ; Linux ; macOS ; Android ; MCP et actions IA ; offre hébergée. Aucune n'est demandée dans le prix de base |
| DV-07 | Maintenance | Analyse d'impact d'une nouvelle version, traitement d'une vulnérabilité après certification, réévaluation ; hypothèse d'une cadence de versions `0.x` rapide |
| DV-08 | Livraison | RTE et ses versions, langue, format, réponses aux questions du CCN, restitution, canal protégé, conservation puis destruction des fournitures |
| DV-09 | Banc | Machines, licences, déplacements, accès distants : fournis par qui, à quel prix |
| DV-10 | Conditions générales | TVA, échéancier, validité de l'offre, annulation, confidentialité, propriété et droit de publier les livrables |

Le calendrier distingue la disponibilité du laboratoire, la remise des fournitures, les travaux, les contre-essais et les échanges avec le CCN. La décision du CCN n'est ni datée ni garantie par le laboratoire.

### 5.3 Arrêt, suspension et reprise

Pour **chaque** cas, l'offre dit qui décide, ce qui est facturé, ce qui est remis, et le prix et le délai d'une reprise.

| Cas | Point à trancher |
| --- | --- |
| Demande jugée non recevable par le CCN | Sort des travaux déjà faits |
| Fourniture absente ou insuffisante au démarrage | Délai pour compléter, suspension ou annulation |
| Vulnérabilité exploitable trouvée | Information immédiate de l'éditeur, durée laissée pour corriger, prix du contre-essai |
| Version modifiée par l'éditeur en cours d'évaluation | Changement accepté, avenant ou nouveau départ |
| Résultat défavorable | Remise du RTE, travaux réutilisables pour une nouvelle demande |
| Abandon ou report par une partie | Préavis, montant dû, restitution des fournitures |
| Nouvelle édition d'un texte applicable | Édition retenue (Q-10), surcoût |
| Suspension ou perte d'un domaine d'agrément | Reprise par un autre centre, remboursement |

## 6. Questions de cadrage et indépendance

### 6.1 Questions administratives

Elles complètent Q-01 à Q-10, sans les répéter. Chaque réponse est datée, attribuée et consignée dans le [suivi](15-suivi-evaluation.md) ; une réponse commerciale du laboratoire et une décision du CCN se consignent séparément.

| ID | Destinataire | Question |
| --- | --- | --- |
| QA-01 | CCN, CESTI | Une plateforme avec bureau distant, terminal et agent `SYSTEM` est-elle recevable en CSPN, au vu des produits comparables du § 2 ? Sa taille impose-t-elle un découpage ? |
| QA-02 | CCN | L'exclusion de l'IA par un profil d'instance, avec le code laissé dans les images, suffit-elle ? Quelle preuve attend le CCN ? |
| QA-03 | CCN, CESTI | Quels domaines d'agrément exiger ? Une association de centres est-elle admise si l'un n'a pas la cryptographie ? |
| QA-04 | CESTI | Quelles versions de Windows, d'hôte Linux et de navigateur figer pour un seul banc ? |
| QA-05 | CESTI | Quelles fournitures sont exigées au démarrage, lesquelles peuvent suivre, et lesquelles resteront hors de la cible publique ? |
| QA-06 | CCN | Qui peut être commanditaire, développeur et titulaire quand deux sociétés interviennent ? Qui signe quoi dans CER-F-01 V14.8 ? |
| QA-07 | CCN, CESTI | Que prévoit CER-P-01 V7.0 en cas d'anomalie, de correctif ou de suspension ? Quand employer CER-F-04 ? |
| QA-08 | CCN | Quelles obligations de suivi des vulnérabilités naissent du certificat, et une politique « dernière version `0.x` seule » y répond-elle (#80) ? |
| QA-09 | CCN, CESTI | Quelles dispositions des guides MFA, TLS et GNU/Linux tracer ? |
| QA-10 | CCN | Un audit financé par l'ANSSI au titre de l'open source peut-il être réutilisé dans une demande CSPN ultérieure ? |

### 6.2 Indépendance entre conseil et évaluation

Deux pages officielles ne disent pas exactement la même chose :

- « Les **évaluateurs** d'un centre impliqués dans le développement (y compris à titre de conseil) d'un produit ou service ne doivent en aucun cas être impliqués dans son évaluation » ([centres d'évaluation, copie du 1er novembre 2026][CENTRES-A]).
- Un **centre** « ne doit en aucun cas être impliqué dans le développement (y compris à titre de conseil) et l'évaluation d'un même produit ou service » ; il peut vendre du conseil si son impartialité n'en est pas affectée ([préparer l'évaluation, copie du 26 novembre 2026][PREPARER-A]).

**Règle de préparation proposée : appliquer la lecture la plus stricte.** Qui conseille, développe ou corrige PALMI ne l'évalue pas. La procédure d'agrément des centres (ANSSI-CSPN-AGR-P-01, v2.0 au catalogue) n'a pas été obtenue : le CCN confirme la lecture.

| Critère | Preuve demandée avant signature |
| --- | --- |
| Aucun conseil, développement, audit préparatoire ou correctif sur PALMI par le centre ou ses évaluateurs | Déclaration écrite du laboratoire, période couverte |
| Aucun lien de capital, de direction ou de sous-traitance avec les sociétés de l'éditeur | Déclarations croisées du laboratoire et de l'éditeur |
| Autres contrats en cours entre les parties | Liste, et avis du laboratoire sur le conflit d'intérêts |
| Cloisonnement entre conseil et évaluation si le groupe du laboratoire fait les deux | Description de l'organisation ; équipes distinctes nommées |
| Préparation confiée à un tiers | Contrat distinct ; le tiers s'engage à ne pas participer à l'évaluation |
| Prix indépendant du résultat | Aucune prime ni remise liée à la certification |
| Aide ponctuelle du laboratoire pendant l'évaluation | Limite écrite entre question sur une fourniture et conseil de conception |
| Sous-traitance d'une partie de l'évaluation | Mêmes déclarations de chaque sous-traitant ; accord du CCN si la procédure l'exige |

## 7. Financement

### 7.1 Programme d'évaluation open source de l'ANSSI

| Point | Constat | Source |
| --- | --- | --- |
| Principe | Depuis 2017, l'ANSSI finance des évaluations de logiciels open source **largement utilisés** par ses bénéficiaires, directement ou dans des produits commerciaux | [Politique open source, copie du 3 décembre 2026][OSS-A] |
| Choix | L'ANSSI **sélectionne** chaque année des logiciels pour un **audit ad hoc ou une évaluation CSPN** | Même page |
| Projet « d'intérêt » | Deux conditions cumulées : important pour de nombreux bénéficiaires, **et** menacé par un manque de support à long terme. Le texte ne dit pas si cette définition vaut critère de sélection des évaluations | Même page, terminologie |
| Déroulement | Piloté par des experts de l'ANSSI, réalisé par un CESTI ; résultats transmis aux développeurs, puis **publiés** après un délai raisonnable | [Liste publique, commit `f71d99b2481d` du 29 septembre 2026][EVAL] |
| Proposer un logiciel | Contacter l'ANSSI. `opensource@ssi.gouv.fr` est l'adresse de son équipe open source (OSPO) | [Suivre les travaux][SUIVRE-A] ; [politique][OSS-A] |
| Demande des bénéficiaires | 188 logiciels cités comme prioritaires dans l'enquête publiée le 3 décembre 2026. Liste non obtenue : la présence d'un outil de prise en main à distance n'est pas connue | [Enquête, copie du 7 décembre 2026][ENQ-A] |
| **Introuvable** | Dossier type, calendrier de candidature, montants, grille de sélection, prise en charge des corrections ou de la préparation, effet rétroactif | — |

**Ce que montre la liste publique.** Sur 18 évaluations CSPN financées depuis 2018, 6 ont abouti à un certificat, 10 se sont terminées sans, 1 a été abandonnée et 1 est terminée, résultats en cours d'analyse. Depuis 2024, la liste compte 11 audits et 1 CSPN. Une sélection mènerait donc plus probablement à un audit qu'à un certificat.

**Situation de PALMI au regard de ces éléments**

| Élément | État |
| --- | --- |
| Licence libre et dépôt public | Oui |
| Usage large par des bénéficiaires de l'ANSSI | **Non établi.** Aucun déploiement attesté n'est versé au dossier |
| Gravité d'une défaillance | Argument fort : l'agent s'exécute en `SYSTEM` sur chaque poste |
| Manque de support à long terme | Non établi : l'éditeur maintient le projet, et un certificat suppose justement un engagement de maintenance (#80) |

En l'état, rien ne permet de compter sur une prise en charge. La piste ne doit donc pas conditionner le calendrier de la démarche payante.

### 7.2 Autre guichet repéré

L'[appel à projets du NCC-FR, copie du 19 novembre 2026][NCC-A], s'adresse aux PME et startups immatriculées en France : subventions de 30 000 € à 100 000 €, relève le 17 février 2027, clôture le 19 janvier 2028, dépôt chez Bpifrance. Ses trois axes portent sur des briques technologiques nommées, sur les prestataires de services et sur la normalisation. **Aucun ne cite l'évaluation CSPN d'un produit** : il ne paraît pas couvrir ce besoin. Le règlement complet n'a pas été lu.

## 8. Présentation du bénéfice pour la communauté — prête, non envoyée

À n'utiliser que si l'éditeur retient la piste du § 7.1. Les passages entre crochets se remplissent avec des faits attestables ; un passage sans preuve se retire.

> **PALMI, un outil libre d'administration à distance**
>
> **Le projet.** PALMI permet d'administrer un parc à distance : bureau, terminal, scripts, fichiers, paquets et correctifs. Le code du serveur, de la console et des agents est publié sous AGPL-3.0. Une organisation peut l'héberger elle-même, sans compte tiers.
>
> **Pourquoi sa sécurité intéresse d'autres que nous.** Un outil de ce type concentre des droits élevés sur tous les postes qu'il gère. Dans son Panorama de la cybermenace 2025, l'ANSSI décrit le recours croissant des attaquants aux outils de ce type, y compris open source. Une faiblesse dans un tel outil touche d'un coup tous les postes administrés, et tous les clients d'un prestataire.
>
> **À qui cela profiterait.** Aux organisations qui veulent garder la maîtrise de leur administration à distance : collectivités, établissements, prestataires et leurs clients. Usage constaté à ce jour : [nombre d'organisations et de postes, preuves, accords pour les citer — à renseigner].
>
> **Ce qui serait réutilisable par tous.** Les corrections, publiées dans le dépôt. Le dossier de préparation, déjà public : cible, menaces, plan de 46 essais, inventaire des composants, outils de contrôle du dossier et du paquet de livraison. Les résultats de l'évaluation, selon les règles de publication de l'ANSSI.
>
> **Ce que nous demandons.** Un avis sur l'intérêt du projet pour votre programme, puis, s'il est retenu, un audit ou une évaluation CSPN. Périmètre proposé : console, serveur et agent Windows x86_64, en auto-hébergement, sans fonction d'IA.
>
> **Ce que nous apporterions.** [Personnes et temps disponibles pour répondre et corriger ; délais de correction ; durée de support — à renseigner après décision de l'éditeur.]
>
> **Ce que nous ne cachons pas.** Le projet est jeune et en version 0.x. Il n'a reçu ni évaluation indépendante, ni certificat. Le profil restreint proposé n'est pas encore développé et nos essais de sécurité sur une version gelée restent à faire. Notre dossier liste ces réserves.
>
> **Autres financements.** [Fonds propres et soutiens prévus, dépenses couvertes, absence de double financement — à renseigner.]

Avant envoi, vérifier la concordance avec le [README](../../../README.md) et le § 7.1. Ne pas écrire que l'ANSSI soutient le projet.

## 9. Bordereau des fournitures

**État au 25 décembre 2026, commit `d56a6935`. Aucune pièce n'est approuvée ni remise.** « Formelle » : attendue au démarrage selon CER-P-02 v5.0 ([01](01-referentiel-et-livrables.md) § 3). « Appui » : pièce de soutien. La liste exigée par CER-F-01 V14.8 reste à confronter.

| Pièce | Nature | État réel | Ce qui manque | Suivi |
| --- | --- | --- | --- | --- |
| Formulaire CER-F-01 | Formelle | Non obtenu, non rempli, non signé | V14.8, identités, signatures | #81 |
| Cible de sécurité ([02](02-cible-de-securite.md)) | Formelle | Projet, révision 0.2, sur 0.17.20 | Lever ou faire accepter RES-01 à RES-17 ; revue signée | #63 |
| Fourniture cryptographique ([04](04-mecanismes-cryptographiques.md)) | Formelle | Préparation relue le 25 décembre ; binaires de la 0.17.20 | Relecture par une personne compétente ; relevés sur le candidat | #64 |
| Guide d'installation ([06](06-installation-securisee.md)) | Formelle | Projet, révision 0.3 ; étapes serveur jouées par l'éditeur | Relecture par un tiers ; procédure du profil ; agent Windows | #71, #79 |
| Guide d'administration ([07](07-administration-utilisation.md)) | Formelle | Projet, révision 0.2, sur 0.17.24 et correctifs à livrer | Points à compléter ; parcours joués par un tiers | #72, #79 |
| Produit, sources et paquet ([10](10-configuration-et-livraison.md)) | Formelle | **Aucun candidat.** Outil de paquet disponible, essayé sur 0.17.20 | Cinq choix ouverts (10 § 11), réglages de Sève à prouver (10 § 9), gel | **#75, en cours** ; #83 |
| Banc et comptes d'essai | Formelle | Non constitué | OS à figer, répartition des moyens (DV-09) | #78, #79 |
| Exclusion des options (document 17) | Appui | Absent du dossier ; profil non développé | Développement, essais TEST-26 et TEST-27 | #65 |
| Architecture ([03](03-architecture-et-flux.md)) | Appui | Révision 0.1, encore sur 0.9.0 | Mise à jour (RES-16) | #63 |
| Menaces ([05](05-menaces-et-risques.md)), matrice ([09](09-matrice-exigences-preuves.md)) | Appui | Révisions 0.3 et 0.2, sur 0.17.20 | Résultats d'essais | #63, #78 |
| Plan d'essais ([08](08-plan-evaluation-et-recette.md)) | Appui | 46 cas, **aucun déclaré exécuté** | Campagne sur le candidat | #78, #82 |
| Vulnérabilités et maintenance ([11](11-vulnerabilites-et-maintenance.md)) | Appui | Révision 0.1, projet non approuvé | Responsables, durée de support, moyens | **#80, en cours** |
| Inventaire et SBOM ([19](19-inventaire-et-sbom.md)) | Appui | Relevé sur 0.17.20, pris comme échantillon | SBOM produites à chaque version ; relevé du candidat | #74 |
| Périmètre ([16](16-perimetre-et-applicabilite.md)), référentiel ([01](01-referentiel-et-livrables.md)) | Appui | Révisions 0.1 | Décision écrite ; textes courants à obtenir | #62 |
| Manifeste ([13](13-manifeste-evaluation.json)) | Appui | Empreintes des documents à jour ; candidat vide | Artefacts du candidat | #75, #83 |

Les vulnérabilités non corrigées, les secrets d'essai et les pièces à diffusion restreinte passent par un canal convenu. Le premier courriel n'en contient aucun.

**Engagements que la démarche demandera. Aucun n'est pris.**

| Engagement | Approbation attendue | Dépend de |
| --- | --- | --- |
| Suivre et traiter les vulnérabilités de la version certifiée | Direction, sur moyens identifiés | #80, texte de VUL-P-01 |
| Durée de support de la version certifiée malgré la cadence `0.x` | Direction et produit | #80 |
| Accès du laboratoire aux sources, au banc et aux personnes | Direction et technique | #75, QA-05 |
| Publier une cible expurgée et respecter les règles de la marque | Direction | MAR-P-01 |
| Ne pas communiquer sur un certificat avant décision | Toute l'équipe | [15](15-suivi-evaluation.md) § 6 |

## 10. Rôles

R = réalise ; A = assume la décision ; C = consulté ; I = informé. Inscrire un rôle ici ne désigne personne.

| Activité | Direction / commanditaire | Responsable produit | Responsable sécurité | Développement / livraison | Exploitant | CESTI / CCN |
| --- | --- | --- | --- | --- | --- | --- |
| Identité des parties, budget et signature | A/R | C | C | I | I | C |
| Nom, version et périmètre | A | R | R | C | C | C / décision de recevabilité |
| Cible, menace et cryptographie | I | A | R | R | C | Revue / validation selon rôle |
| Correction des écarts | I | A | C | R | C | I selon phase |
| Guides et banc | I | A | C | R | R | C |
| Gel et remise des fournitures | I | A | C | R | C | Réception |
| Évaluation indépendante et RTE | I | C | C | C | C | CESTI responsable |
| Décision de certification | I | I | C | I | I | CCN/ANSSI responsable |
| Support et continuité | A | R | R | R | C | Décisions selon procédure |

## 11. Registre des décisions à obtenir

| ID | Décision | Porteur | État au 25 décembre 2026 | Preuve de résolution |
| --- | --- | --- | --- | --- |
| ADM-01 | Personnes morales, concepteur, titulaire et droits sur le code | Direction | Ouverte | Fiche validée et pièces légales, hors du dépôt |
| ADM-02 | Nom commercial et version candidate | Produit | Ouverte (D-04, #83) | Décision écrite, tag et manifeste |
| ADM-03 | Configuration Windows et variantes | Produit, sécurité | Choix par délégation (D-01, D-03) ; DS-04 confirmé par l'humain | Décision écrite, puis avis du CESTI et du CCN |
| ADM-04 | IA, MCP et interfaces actives | Sécurité | Exclusion choisie par délégation (D-01), non prouvée | Décision écrite, preuves de #65, avis du CCN |
| ADM-05 | Support de la version évaluée | Direction, produit | Ouverte (#80) | Politique approuvée, moyens et durée |
| ADM-06 | Laboratoire, impartialité et devis | Direction | Ouverte ; personne n'est consulté | Déclarations du § 6.2, offre acceptée |
| ADM-07 | Textes et guides applicables | Sécurité, CESTI | Ouverte ; V14.8 et V7.0 repérées, non lues | Textes archivés avec empreinte, liste approuvée |
| ADM-08 | Budget et financement | Direction | Ouverte | Budget disponible ; accord écrit s'il y a un financement |
| ADM-09 | Personnes, accès et calendrier du banc | Technique, exploitant | Ouverte | Plan de mise à disposition validé |
| ADM-10 | Remise de la demande | Signataire habilité | Ouverte | Formulaire signé, bordereau, accusé de réception |
| ADM-11 | Lieu des pièces légales, devis et échanges | Direction | Ouverte | Lieu, liste nominative des accès, durée de conservation |
| ADM-12 | Se présenter ou non au programme open source | Direction | Ouverte ; présentation prête (§ 8) | Décision écrite ; date et auteur de l'envoi |

Le dépôt ne garde que l'identifiant, la date et l'état d'une pièce confidentielle, jamais son contenu.

## 12. Projet de courriel aux laboratoires — non envoyé

L'envoi revient à une personne autorisée par l'éditeur, après ADM-01, ADM-06 et ADM-11.

**Destinataire :** contact CSPN du laboratoire, sur la [page officielle][CESTI]. **Objet :** Cadrage d'une évaluation CSPN — PALMI, administration de parcs à distance

> Bonjour,
>
> Nous préparons l'évaluation CSPN de PALMI, une plateforme libre (AGPL-3.0) d'administration et de prise en main à distance de parcs informatiques.
>
> Le périmètre proposé comprend la console web, le serveur et l'agent Windows x86_64, en auto-hébergement sous Linux. Les fonctions d'IA, les autres agents et l'offre hébergée en sont exclus. Le profil qui doit fermer ces fonctions n'est pas encore développé, et aucune version candidate n'est gelée.
>
> Nous disposons d'un dossier de préparation : cible, architecture, description des mécanismes cryptographiques, analyse de menaces, guides, plan d'essais et liste de réserves. Il n'est ni approuvé ni définitif.
>
> Nous souhaitons :
>
> - votre avis sur la recevabilité et la taille du périmètre ;
> - une estimation de cadrage, avec les lignes séparées de la demande jointe et vos conditions d'arrêt et de reprise ;
> - vos domaines d'agrément en cours de validité et votre disponibilité ;
> - une déclaration d'indépendance, et votre position si une préparation vous était demandée ;
> - la liste des fournitures attendues et le canal pour vous les transmettre.
>
> Un devis ferme vous sera demandé sur la version gelée de la cible.
>
> Le code est public : https://github.com/pulsemyit/Palmi
>
> Cordialement,
>
> [Nom, qualité, société et coordonnées du signataire — à renseigner]

Une question de recevabilité au CCN et la présentation à l'équipe open source de l'ANSSI (§ 8) sont deux envois distincts.

## Sources

Consultées le 25 décembre 2026. `cyber.gouv.fr` refuse les lectures automatisées et ce filtre n'a pas été contourné. Ses pages ont été lues dans leur dernière copie publique de l'Internet Archive, dont la date est indiquée. « Texte indexé » désigne le contenu rendu par un moteur de recherche limité au domaine officiel : c'est un indice, à confirmer dans un navigateur.

| Source | Lecture |
| --- | --- |
| [Catalogue des documents CSPN][CAT] | Texte indexé ; [copie du 19 avril 2026][CAT-A] |
| [Centres d'évaluation CSPN][CESTI] | Texte indexé ; [copie du 14 juillet 2026][CESTI-A] |
| [Les centres d'évaluation][CENTRES] et [Préparer l'évaluation][PREPARER] | Copies du [1er novembre][CENTRES-A] et du [26 novembre 2026][PREPARER-A] |
| [FAQ certification][FAQ] | [Copie du 7 décembre 2026][FAQ-A] |
| [Suivre les travaux en cours][SUIVRE] | [Copie du 11 juillet 2026][SUIVRE-A] |
| [Politique open source][OSS] et [enquête auprès des bénéficiaires][ENQ] | Copies du [3 décembre][OSS-A] et du [7 décembre 2026][ENQ-A] |
| [Évaluations open source financées][EVAL] | Lue en ligne, dépôt GitHub de l'ANSSI |
| [Appel à projets NCC-FR][NCC] | [Copie du 19 novembre 2026][NCC-A] |
| [Catalogue des visas][VISAS], mis à jour le 17 décembre 2026 | Fichier obtenu, SHA-256 `af3cfbe70d7af144dba5e76b62f4f0dedee41c5a96bda05453d84a626792d356` |
| Rapport [WAPT 2026/12][WAPT] | Fichier obtenu, SHA-256 `57b6e4be2377c436d6c3f90dc73aaa31d47a31c475cec6b8efa8ddccbc942bb0` |
| Rapport [Tanium 2025/04][TANIUM] | Fichier obtenu, SHA-256 `b57d1e0219285b8637ca7119ea19d8df8a149631ff6794ae572bbf5155803d08` |
| Rapport [PARSEC 2026/18][PARSEC] | Fichier obtenu, SHA-256 `37a1a965c1fa6ab9835ea1607718b1ee50cc5c64fe0decd8a14b4e28fb9f0a85` |
| [Panorama de la cybermenace 2025][CTI], CERTFR-2026-CTI-002 | Fichier obtenu, SHA-256 `37f7493261a4fefb5fc442026dd72134ccbe7010dad4038f10dedb50b99febd1` ; usage d'un outil open source de prise en main par des attaquants, page 27 du fichier |

[CAT]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/certification-de-produits/referentiel-dexigences-pour-la-certification/documents-applicables-certification-de-securite-de-premier-niveau/
[CAT-A]: https://web.archive.org/web/20260419074720/https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/certification-de-produits/referentiel-dexigences-pour-la-certification/documents-applicables-certification-de-securite-de-premier-niveau/
[CESTI]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/evaluer-les-produits-et-services/centres-evaluation/centres-evaluation-cspn/
[CESTI-A]: https://web.archive.org/web/20260714094254/https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/evaluer-les-produits-et-services/centres-evaluation/centres-evaluation-cspn/
[CENTRES]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/evaluer-les-produits-et-services/centres-evaluation/
[CENTRES-A]: https://web.archive.org/web/20261101201455/https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/evaluer-les-produits-et-services/centres-evaluation/
[PREPARER]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/evaluer-les-produits-et-services/preparer-levaluation/
[PREPARER-A]: https://web.archive.org/web/20261126214304/https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/evaluer-les-produits-et-services/preparer-levaluation/
[FAQ]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/faq-qualification-certification/
[FAQ-A]: https://web.archive.org/web/20261207172309/https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/faq-qualification-certification/
[SUIVRE]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/suivre-les-travaux-en-cours/
[SUIVRE-A]: https://web.archive.org/web/20260711174319/https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/suivre-les-travaux-en-cours/
[OSS]: https://cyber.gouv.fr/enjeux-technologiques/open-source/
[OSS-A]: https://web.archive.org/web/20261203005422/https://cyber.gouv.fr/enjeux-technologiques/open-source/
[ENQ]: https://cyber.gouv.fr/actualites/resultats-enquete-maturite-beneficiaires-open-source/
[ENQ-A]: https://web.archive.org/web/20261207233532/https://cyber.gouv.fr/actualites/resultats-enquete-maturite-beneficiaires-open-source/
[EVAL]: https://github.com/ANSSI-FR/.github/blob/main/profile/evaluations.md
[NCC]: https://cyber.gouv.fr/actualites/appel-a-projets-national-du-ncc-fr-soutien-au-developpement-de-solutions-de-cybersecurite/
[NCC-A]: https://web.archive.org/web/20261119050700/https://cyber.gouv.fr/actualites/appel-a-projets-national-du-ncc-fr-soutien-au-developpement-de-solutions-de-cybersecurite/
[VISAS]: https://messervices.cyber.gouv.fr/visas/catalogue-produits-services-profils-de-protection-sites-certifies-qualifies-agrees-anssi.pdf
[WAPT]: https://messervices.cyber.gouv.fr/visas/ANSSI-CSPN-2026-12-rapport.pdf
[WAPTC]: https://messervices.cyber.gouv.fr/visas/ANSSI-CSPN-2026-12-cible.pdf
[TANIUM]: https://messervices.cyber.gouv.fr/visas/ANSSI-CSPN-2025-04-rapport.pdf
[PARSEC]: https://messervices.cyber.gouv.fr/visas/ANSSI-CSPN-2026-18-rapport.pdf
[CTI]: https://cert.cyber.gouv.fr/uploads/CERTFR-2026-CTI-002.pdf
