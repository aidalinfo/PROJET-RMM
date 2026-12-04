# Fiche de cadrage administratif et consultation CSPN

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-ADM-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Fiche de préparation non signée ; aucune demande envoyée |
| Base technique | PROJET-RMM 0.9.0, commit `1bdb78cfc7ba27d708d3f8c014b803f89af57077` |
| Décision recherchée | Définir un périmètre recevable, les fournitures et un devis de laboratoire |

Cette fiche collecte les informations du projet et les décisions nécessaires au premier échange. Elle accompagne les documents techniques du dossier. Le dépôt officiel utilisera le formulaire **ANSSI-CSPN-CER-F-01 v14.8**, ou sa version en vigueur à la date d'envoi, récupéré depuis le [catalogue ANSSI][CAT]. Le corps du formulaire v14.8 n'a pas été récupéré pendant cette préparation : les rubriques ci-dessous sont une fiche projet indépendante, sans reproduction de formulaire ni signature présumée.

## 1. Identification des parties

| Champ | Information disponible / action requise |
| --- | --- |
| Marque et organisation porteuse déclarées | Pulse myIT ; le dépôt mentionne Aidalinfo / Pulse myIT |
| Personne morale commanditaire | À confirmer sur les pièces légales de l'entité qui signera et financera |
| Personne morale conceptrice | À confirmer ; distinguer la marque, le titulaire des droits et les éventuels sous-traitants |
| Titulaire souhaité du futur certificat | À décider avec le CESTI et le CCN |
| SIREN, forme juridique, siège, adresse de facturation | Non fournis dans cette fiche ; à renseigner par le porteur |
| Signataire et pouvoir | À confirmer ; aucune signature ni délégation ajoutée |
| Interlocuteur projet proposé | Maxime Rolland, à confirmer pour le dossier officiel |
| Contact sécurité publié dans le dépôt | `hello@pulsemyit.fr` ; destinataires et suppléance à vérifier |
| Référent technique | À nommer |
| Responsable de la maintenance | À nommer et associer à une capacité de support approuvée |
| CESTI | Non sélectionné |
| Référence de dossier CCN | Aucune attribuée à notre connaissance |
| Observateur éventuel | À décider ; aucun client ni sponsor n'est désigné sans accord |

Les coordonnées légales, les effectifs, le chiffre d'affaires, le nombre de clients et les déploiements ne doivent pas être déduits d'une marque ou d'un README. Leur preuve et leur validation appartiennent au commanditaire.

## 2. Description préremplie du projet

| Champ | Proposition issue du dépôt et de la revue |
| --- | --- |
| Nom de code | PROJET-RMM ; nom commercial définitif à confirmer |
| Dépôt | <https://github.com/aidalinfo/PROJET-RMM> |
| Accès au code pour l'évaluation | Accès au commit et à ses dépendances à organiser ; visibilité publique effective à vérifier avant candidature open source |
| Licence déclarée | AGPL-3.0-only ; vérifier inventaire des licences et droits sur les éléments de la livraison |
| Catégorie | Administration et maintenance à distance des parcs informatiques |
| Fonctions métier | Bureau distant, terminal et commandes, scripts, déploiement de paquets/correctifs, inventaire et journaux, transfert de fichiers |
| Architecture | Console Nuxt/Better Auth, services Rust API/gateway/relais/tâches, agents privilégiés, base PostgreSQL, déploiement avec proxy |
| Organisation des utilisateurs | Administration de plusieurs organisations ; rôles et permissions à spécifier précisément |
| Version examinée | 0.9.0 ; cette version ne vaut pas choix du futur candidat |
| Profil initial proposé | Auto-hébergement, pile serveur/console Linux amd64, agent Windows x86_64, configurations à figer |
| Variantes existantes | Linux, macOS, Android ; aucune couverture implicite par l'évaluation proposée |
| Automatisation | Interfaces MCP/OAuth et fonctions IA, y compris actions ; désactivation initiale envisagée, à démontrer et faire accepter |
| Fonctions de sécurité candidates | Authentification, autorisation, séparation des organisations, identité agent, protection des communications, contrôle des opérations, mise à jour et journalisation |
| Objectif | Faire évaluer des propriétés de sécurité précises dans une configuration reproductible |
| État de préparation | Revue statique et dossier éditeur en cours ; essais indépendants, arbitrages et preuves de livraison à compléter |

La description engage le périmètre fonctionnel proposé dans [02 — cible de sécurité](02-cible-de-securite.md). Le laboratoire doit pouvoir apprécier le produit dans son ensemble, y compris les fonctions non revendiquées qui créent une surface d'attaque. La présence d'un mode désactivé dans l'interface ne démontre pas à elle seule l'absence de routes accessibles.

## 3. Questions à soumettre au CESTI et au CCN

Les réponses doivent être datées, attribuées à leur auteur et conservées dans [15 — suivi de l'évaluation](15-suivi-evaluation.md). Une réponse commerciale du laboratoire et une décision de recevabilité du CCN sont enregistrées séparément.

| Sujet | Questions concrètes | Décision attendue |
| --- | --- | --- |
| Recevabilité RMM | Le périmètre console, serveur et agent privilégié constitue-t-il un produit recevable dans le schéma CSPN ? Sa complexité est-elle compatible avec le cadre actuel ? | Avis de cadrage puis validation selon la procédure |
| Domaines d'agrément | Quels domaines logiciel, web et cryptographie sont nécessaires ? Une association de laboratoires est-elle requise ? | Liste des compétences et responsabilités |
| Périmètre Windows | Une configuration Windows x86_64 peut-elle être retenue initialement ? Quelles versions de Windows, navigateur et hôte Linux faut-il figer ? | Matrice des configurations et conditions d'extension |
| Variantes | Comment traiter le code partagé et les routes Linux, macOS et Android restant dans le serveur ? La NOTE-21 relative aux gammes est-elle pertinente ? | Exclusions justifiées ou extension du périmètre |
| Android | Si l'agent Android est inclus ultérieurement, quelles exigences NOTE-08, preuves de signature et conditions de support sont attendues ? | Lot séparé ou inclusion explicitement chiffrée |
| IA et MCP | La désactivation proposée suffit-elle ? Quels contrôles doivent rester évalués pour OAuth, actions, approbations et sessions ? Quels éléments sont à soumettre préalablement au CCN ? | Décision d'éligibilité et preuve de désactivation/contrôle |
| Auto-hébergement et cloud | Quelle frontière retenir pour Caddy, les images, PostgreSQL, Docker et le système hôte ? NOTE-06 s'applique-t-elle au profil proposé ou à une future offre hébergée ? | Frontières et hypothèses acceptables |
| Cryptographie | Quels éléments source, paramètres, fournisseurs par plateforme et mécanismes de clés faut-il remettre selon CRY-P-01 v5.0 et PG-083 v3.00 ? | Liste des fournitures et éventuelle charge spécifique |
| Mise à jour | Quelles propriétés d'authenticité, d'autorisation du retour arrière et de protection des clés doivent être démontrées ? | Fonctions revendiquées et tests attendus |
| Administration | Quelles dispositions applicables des guides MFA/mots de passe, TLS et GNU/Linux faut-il tracer ? | Matrice d'applicabilité et exceptions éventuelles |
| Fournitures | Quels formats, langues, révisions et exemplaires sont requis ? Quels éléments peuvent être absents de la future cible publique ? | Bordereau de livraison accepté |
| Banc | Qui fournit les VM, postes, licences OS, réseaux et comptes ? Quels droits et accès distants sont nécessaires au laboratoire ? | Répartition des moyens et protocole d'accès |
| Arrêt et correction | Que prévoit CER-P-01 v7.0 pour anomalie, information manquante, correctif ou poursuite d'évaluation ? | Règles d'échange et coûts associés |
| Maintenance | Comment préparer MAI-P-01 v1.1 avec une cadence 0.x ? Quel impact si seule la version la plus récente est supportée ? | Politique de support et mécanisme de continuité |
| Indépendance | Qui peut assurer la préparation ou le pré-audit sans compromettre l'impartialité du laboratoire évaluateur ? | Répartition des prestations et équipes |

La [FAQ ANSSI][FAQ] précise que la sécurité d'un produit ne peut reposer sur de l'IA et qu'une intégration fonctionnelle d'IA doit être discutée avec le CCN. Les décisions techniques de sécurité doivent donc être déterministes et vérifiables ; un modèle génératif n'est pas présenté comme autorité de confiance.

## 4. Demande de devis structurée

Envoyer la même cible candidate et le même inventaire à chaque laboratoire consulté afin de comparer des prestations de portée identique. Demander des lignes séparées pour :

- cadrage et examen de recevabilité, en précisant leur articulation avec le CCN ;
- pré-évaluation éventuelle et limites de l'accompagnement ;
- évaluation formelle, analyse cryptographique et production du RTE ;
- coûts du banc, licences, équipements, déplacements et mises à disposition ;
- analyse d'une correction, poursuite éventuelle et reprise après interruption ;
- analyse d'impact ou continuité d'assurance pour les versions suivantes ;
- extensions aux autres agents ou modes de déploiement ;
- options, TVA, échéancier de facturation, validité du devis, règles d'annulation et propriété des livrables.

Demander un calendrier distinguant disponibilité du laboratoire, préparation éditeur, remise des fournitures, travaux, questions du CCN et éventuelle décision. Aucune durée ni date d'obtention n'est garantie dans cette fiche. L'offre doit préciser les hypothèses de charge et le traitement d'un changement de périmètre.

La [FAQ officielle][FAQ] indique que le service de certification de l'ANSSI relève du service public et est gratuit ; le prix de l'évaluation est fixé par contractualisation avec le CESTI. Les fourchettes évoquées lors d'un échange commercial antérieur ne sont ni un devis ni un engagement du laboratoire.

## 5. Piste de financement open source

La [politique open source de l'ANSSI][OSS] décrit la sélection annuelle de logiciels pour des audits ad hoc ou des évaluations suivant le schéma CSPN. Le financement est une possibilité à solliciter ; il ne constitue pas un droit attaché à l'AGPL, à une entreprise française ou à la seule nature sensible du RMM.

Préparer un dossier court comprenant :

| Information | Élément à apporter |
| --- | --- |
| Intérêt cyber | Conséquences potentielles de la compromission d'un RMM et protections apportées aux exploitants |
| Usage concret | Déploiements, pilotes et utilisateurs attestables ; distinguer les objectifs d'adoption des installations réelles |
| Intérêt collectif | Bénéficiaires susceptibles d'utiliser le logiciel ou ses composants et corrections partageables |
| Gouvernance | Mainteneurs, processus de contribution, propriétaire des versions, politique de vulnérabilités |
| Pérennité | Ressources existantes, besoin de financement et engagements de maintenance réalistes |
| Licence et disponibilité | Licence, visibilité effective, dépendances et possibilité de reconstruire les livraisons |
| Préparation | Cible candidate, revue d'écarts, correctifs à traiter, documentation et banc proposé |
| Cofinancement | Soutiens privés envisagés, affectation des fonds et absence de financement en double d'une même dépense |

L'OSPO peut être contacté à `opensource@ssi.gouv.fr` pour cette piste. Le dossier devra demander quels coûts, engagements de remédiation et conditions de publication seraient pris en charge. Aucune sélection, somme, remboursement ni financement rétroactif n'est présumé. L'étude d'un financement peut avancer en parallèle du durcissement, sans annoncer que le projet est soutenu officiellement par l'ANSSI.

## 6. RACI de la démarche

R = réalise ; A = assume la décision du porteur ; C = consulté ; I = informé. Les décisions réglementaires et de certification restent prises par les organismes compétents.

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

Les noms, suppléants, disponibilités et moyens sont à inscrire dans le suivi. L'inscription d'un rôle dans cette matrice ne prouve pas sa désignation.

## 7. Bordereau des fournitures proposées

| Fourniture | Document du dossier / état |
| --- | --- |
| Référentiel et applicabilité | [01](01-referentiel-et-livrables.md), éditions courantes à compléter |
| Cible | [02](02-cible-de-securite.md), projet à discuter |
| Architecture et flux | [03](03-architecture-et-flux.md), inventaire de la configuration à figer |
| Spécification cryptographique | [04](04-mecanismes-cryptographiques.md), paramètres et sources à compléter |
| Menaces et risques | [05](05-menaces-et-risques.md), analyse éditeur |
| Guide d'installation | [06](06-installation-securisee.md), recette d'installation à produire |
| Guide d'administration/utilisation | [07](07-administration-utilisation.md), fonctions réellement disponibles à vérifier |
| Plan et résultats d'essais | [08](08-plan-evaluation-et-recette.md), tests non exécutés explicitement signalés |
| Traçabilité exigences/preuves | [09](09-matrice-exigences-preuves.md) |
| Configuration, livraison, dépendances | [10](10-configuration-et-livraison.md) |
| Vulnérabilités et maintenance | [11](11-vulnerabilites-et-maintenance.md), procédure proposée |
| Manifeste des artefacts | [13](13-manifeste-evaluation.json), empreintes réelles à renseigner |
| Écarts et suivi | [14](14-registre-issues.md), [15](15-suivi-evaluation.md) |
| Sources et produit | Commit, tag candidat, binaires/images/digests, migrations, scripts et banc à remettre |
| Formulaire officiel | CER-F-01 courant, à récupérer, compléter et signer par les personnes habilitées |

Les détails de vulnérabilités, secrets de test et annexes à diffusion limitée sont transmis par un canal convenu. Le premier courriel ne contient pas de secrets opérationnels ni de preuve d'exploitation.

## 8. Registre des décisions à obtenir

| ID | Décision | Porteur | Preuve de résolution |
| --- | --- | --- | --- |
| ADM-01 | Personnes morales, concepteur et titulaire | Direction | Fiche validée et pièces légales |
| ADM-02 | Nom commercial et version candidate | Produit | Décision écrite, tag et manifeste |
| ADM-03 | Configuration Windows / variantes | Produit + sécurité | Avis de cadrage consigné |
| ADM-04 | Traitement IA/MCP et interfaces actives | Sécurité | Décision du CCN selon besoin et preuves techniques |
| ADM-05 | Support de la version évaluée après nouvelle 0.x | Direction + produit | Politique approuvée, ressources et durée |
| ADM-06 | Laboratoire, impartialité et devis | Direction | Offre acceptée et responsabilités identifiées |
| ADM-07 | Corpus actuel et guides applicables | Sécurité + CESTI | Matrice d'applicabilité approuvée |
| ADM-08 | Financement et condition de lancement | Direction | Budget disponible ; éventuel accord de financement écrit |
| ADM-09 | Personnes, accès et calendrier du banc | Technique + exploitant | Plan de mise à disposition validé |
| ADM-10 | Remise de la demande | Signataire habilité | Formulaire signé, bordereau et accusé de réception |

Les dates de décision et responsables nominatifs restent à fixer. Les échanges ne sont pas assimilés à une acceptation tant que le point concerné n'est pas explicitement confirmé.

## 9. Projet de courriel de cadrage — non envoyé

**Destinataire envisagé :** contact du CESTI à sélectionner. Une demande de recevabilité peut ensuite être adressée au CCN selon ses modalités ; la candidature open source constitue un échange distinct avec l'OSPO.

**Objet :** Cadrage d'une évaluation CSPN — plateforme d'administration distante PROJET-RMM

Bonjour,

Nous préparons une démarche d'évaluation de sécurité pour PROJET-RMM, une plateforme d'administration et de maintenance à distance de parcs informatiques portée par Pulse myIT et distribuée sous licence AGPL-3.0.

Le produit comprend une console Nuxt avec Better Auth, des services serveur en Rust et des agents privilégiés. Il permet notamment le bureau distant, l'exécution de commandes et de scripts, le transfert de fichiers et le déploiement de logiciels. Son modèle prévoit plusieurs organisations sur une même instance.

Nous souhaitons cadrer un premier périmètre comprenant la console, le serveur et l'agent Windows x86_64, en auto-hébergement. Le dépôt contient également des agents Linux, macOS et Android ainsi que des interfaces MCP/OAuth et des fonctions IA permettant certaines actions. Nous envisageons leur désactivation dans le profil initial, sous réserve d'une isolation démontrée et de l'avis des acteurs du schéma.

Nous disposons d'un premier dossier éditeur : cible candidate, architecture, inventaire cryptographique, analyse de menaces, guides, plan d'essais et registre d'écarts. Ces documents restent en préparation et ne revendiquent aucune conformité acquise. La version 0.9.0 sert de base à notre revue ; la version à remettre sera fixée après traitement des points bloquants.

Nous souhaiterions un échange pour préciser :

- la recevabilité et la taille du périmètre au regard de CER-P-01 v7.0 ;
- les domaines d'agrément et modalités d'analyse cryptographique nécessaires ;
- le traitement des variantes, de l'IA/MCP et des composants d'environnement ;
- les fournitures et moyens de test attendus ;
- les conditions d'une éventuelle pré-évaluation et la préservation de l'indépendance ;
- le prix de l'évaluation, les options, les conditions de reprise et le calendrier prévisionnel ;
- la continuité d'assurance à prévoir pour les versions suivantes.

Le dépôt du projet est accessible à l'adresse suivante ; les modalités d'accès aux sources et documents peuvent être convenues avec vous :
https://github.com/aidalinfo/PROJET-RMM

Merci de nous indiquer les informations complémentaires utiles à cette première analyse et le canal adapté pour transmettre le dossier technique.

Bien cordialement,

Maxime Rolland
Pulse myIT
Coordonnées et qualité du signataire à confirmer avant envoi

## Sources

Les données produit proviennent des fichiers du dépôt identifiés dans le dossier, notamment README, SECURITY.md, Cargo.toml et les guides de release. Les éléments administratifs non vérifiés sont explicitement laissés à confirmer. Sources institutionnelles consultées le 4 décembre 2026 :

- [Catalogue officiel CSPN][CAT].
- [FAQ officielle certification][FAQ].
- [Politique open source de l'ANSSI][OSS], rubrique évaluations de sécurité.
- [Préparer l'évaluation][PREPARER], notamment indépendance des centres.

[CAT]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/certification-de-produits/referentiel-dexigences-pour-la-certification/documents-applicables-certification-de-securite-de-premier-niveau/
[FAQ]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/faq-qualification-certification/
[OSS]: https://cyber.gouv.fr/enjeux-technologiques/open-source/
[PREPARER]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/evaluer-les-produits-et-services/preparer-levaluation/
