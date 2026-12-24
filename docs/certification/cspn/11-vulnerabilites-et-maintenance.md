# Gestion des vulnérabilités et maintien de la confiance

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-VUL-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Projet de procédure, non approuvé ; engagements nouveaux à valider |
| Base examinée | PROJET-RMM 0.9.0, commit `1bdb78cfc7ba27d708d3f8c014b803f89af57077` |
| Propriétaire proposé | Responsable sécurité produit, à nommer |
| Approbation proposée | Direction, responsable produit et responsable exploitation |

## 1. Politique existante et décisions encore ouvertes

La politique publiée dans [SECURITY.md](../../../SECURITY.md) est le point de départ. Elle prévoit :

- le signalement privé via GitHub Security Advisories ou `hello@pulsemyit.fr`, et l'absence d'issue publique de vulnérabilité ;
- un accusé de réception sous **cinq jours ouvrés** ;
- un échange privé pendant l'analyse et la correction ;
- une publication coordonnée de l'avis avec la version corrigée, avec crédit du rapporteur s'il le souhaite ;
- le support de sécurité de **la dernière version publiée en 0.x uniquement** ;
- la mise à jour du serveur avant celle des agents.

Ces éléments sont observés dans la documentation ; cette revue n'a pas contrôlé l'activation effective du signalement privé, l'accès à la boîte de réception, le suivi des délais ou la liste des personnes qui assurent la permanence.

Les responsables, fenêtres de triage, délais internes, registres et contrôles définis ci-dessous sont **proposés**. Ils ne modifient pas automatiquement SECURITY.md, un contrat client ou une obligation de notification. Une décision explicite et une preuve de mise en œuvre sont nécessaires pour les rendre opposables.

## 2. Gouvernance proposée

| Rôle | Mission | Désignation |
| --- | --- | --- |
| Direction / commanditaire | Arbitrer ressources, support, risque résiduel, communication et relation contractuelle | Personne et suppléant à nommer |
| Responsable sécurité produit | Recevoir, qualifier, coordonner, tenir le registre privé et assurer la liaison avec le CESTI/CCN | À nommer |
| Responsable technique | Corriger, analyser les chemins voisins, préparer les tests et les notes techniques | À nommer |
| Responsable de livraison | Identifier les artefacts, organiser la release et contrôler les preuves de provenance | À nommer |
| Exploitant | Réduire l'exposition, appliquer les mesures et vérifier le déploiement sur les instances dont il a la charge | Selon instance |
| Responsable relation utilisateurs | Préparer les messages de mitigation et l'avis coordonné | À nommer |

Une même personne peut cumuler certains rôles dans une petite équipe. La validation d'une correction sensible doit cependant bénéficier d'une seconde lecture identifiable. Le planning doit prévoir un suppléant et le traitement des congés. Aucune astreinte 24 h/24 n'est supposée par ce document.

### RACI de traitement

R = réalise ; A = assume la décision finale ; C = consulté ; I = informé. Le CESTI et le CCN conservent leurs décisions indépendantes ; ce tableau n'impose aucun engagement à ces organismes.

| Activité | Direction | Sécurité produit | Technique | Livraison | Exploitant |
| --- | --- | --- | --- | --- | --- |
| Réception et triage | I | A/R | C | I | C |
| Mesure conservatoire d'une instance | I | C | C | I | A/R |
| Correction et tests | I | A | R | C | C |
| Approbation de la release de sécurité | A | C | C | R | I |
| Analyse d'impact sur la cible candidate/certifiée | I | A/R | C | C | C |
| Relation CESTI/CCN et dossier d'impact | A | R | C | C | I |
| Communication coordonnée | A | R | C | C | C |

## 3. Registre privé des vulnérabilités

Chaque signalement reçoit un identifiant interne sans données sensibles dans son libellé. Le registre conserve : date de réception et d'accusé, rapporteur et consentement au crédit, composant, versions concernées, configuration, prérequis, impact, caractère exploité ou non connu, preuve contrôlée, sévérité motivée, responsable, mesures conservatoires, correction, tests, artefacts, décision de communication et clôture.

La reproduction utilise un banc isolé et des données fictives. Les secrets, jetons, dumps et traces client sont expurgés avant partage. Le dossier privé conserve les éléments nécessaires à l'analyse ; un ticket de suivi visible plus largement peut pointer vers cet identifiant, sans fournir de procédure d'exploitation.

États proposés : `reçu` → `en qualification` → `confirmé` ou `non reproduit / hors périmètre` → `mesure conservatoire` → `correctif en revue` → `recette` → `livraison disponible` → `communication coordonnée` → `clôturé`. Un rejet exige une justification et ne supprime pas l'historique.

### Fiche de traitement

| Champ | Valeur à renseigner |
| --- | --- |
| Identifiant / responsable | Référence interne et personnes chargées du traitement |
| Version / composant / configuration | Serveur, console, agent et architecture ; version candidate ou certifiée si concernée |
| Bien et frontière atteints | Référence B/FS/T de la cible, organisation, machine, rôle, hôte |
| Conditions | Authentification nécessaire, exposition, privilège, interaction et capacité de l'attaquant |
| État de preuve | Hypothèse, reproduction sur banc, résultat confirmé ; ne pas confondre les trois |
| Impact | Confidentialité, intégrité, disponibilité ; étendue à un poste, une organisation ou plusieurs |
| Mesure conservatoire | Action, responsable, effet attendu, vérification et durée prévue |
| Correctif | Commit, revue indépendante, migration et compatibilité |
| Preuves | Tests avant/après, versions réellement exécutées, fichiers expurgés et identifiants de campagne |
| Impact certification | Cible, guides, crypto ou hypothèses modifiés ; avis CESTI/CCN requis |
| Publication | Version corrigée disponible, destinataires informés, accord de coordination et texte approuvé |

## 4. Priorisation et objectifs internes proposés

Le niveau est motivé par l'impact sur un RMM privilégié, pas uniquement par une note automatique. Une dépendance vulnérable mais non atteignable dans la configuration ne reçoit pas le même traitement qu'un contournement d'organisation effectivement exposé ; l'argument doit être vérifiable.

| Niveau proposé | Exemple d'impact | Objectif de première analyse après réception | Objectif de traitement après confirmation |
| --- | --- | --- | --- |
| Critique | Compromission distante privilégiée, atteinte inter-organisations majeure, compromission d'une clé de livraison, exploitation active | Même jour ouvré ; escalade immédiate dès prise de connaissance | Mesure conservatoire dans les 24 h si réalisable ; objectif de correction sous 7 jours calendaires |
| Élevé | Escalade de rôle, accès sensible non autorisé, défaut important de révocation | Un jour ouvré | Objectif de correction sous 15 jours calendaires |
| Modéré | Dégradation limitée avec prérequis importants ou mesure compensatoire efficace | Trois jours ouvrés | Objectif de correction sous 30 jours calendaires |
| Faible | Défense supplémentaire sans compromission démontrée | Cinq jours ouvrés | Planification documentée, objectif de correction sous 90 jours calendaires |

**Cette matrice est une proposition de pilotage.** Elle n'est ni un délai ANSSI, ni un engagement déjà fourni aux utilisateurs. La direction doit approuver les moyens, horaires, suppléances et capacités de livraison avant toute publication. L'accusé sous cinq jours ouvrés prévu par SECURITY.md demeure l'engagement documentaire existant. Les cas critiques ne doivent pas attendre sa limite pour être traités une fois connus.

Si une échéance proposée n'est pas tenable, le responsable documente la raison, une mesure compensatoire, une nouvelle date et l'arbitrage. Une acceptation interne du risque ne vaut pas maintien du certificat ou accord du CCN.

## 5. Correction, validation et livraison

La [procédure de release](../../exploitation/release.md) impose une version cohérente du serveur, de la console et des agents, une montée de version, les contrôles Sève, puis l'intégration. Les images et artefacts sont associés à leur release ; une modification de contenu ne doit pas être publiée sous une version déjà livrée. L'étape de publication des agents sur une instance reste manuelle et nécessite un administrateur autorisé. Elle est distincte de la construction par la CI.

Pour une correction de sécurité :

1. Restreindre l'accès aux échanges de vulnérabilité et organiser la correction conformément aux droits de travail du dépôt.
2. Identifier toutes les variantes concernées, y compris les bibliothèques et services partagés par les agents exclus d'un périmètre CSPN initial.
3. Créer un test pertinent qui échoue avant correction et réussit après, puis examiner les chemins analogues et les refus attendus.
4. Exécuter les contrôles du projet via Sève. Un résultat de compilation Windows ne remplace pas l'essai sur un Windows installé.
5. Vérifier la migration, les anciens agents encore présents, la révocation des sessions et le retour arrière autorisé.
6. Produire une nouvelle release, ses empreintes, ses preuves de provenance et les guides adaptés ; appliquer [10 — configuration et livraison](10-configuration-et-livraison.md).
7. Déployer le serveur avant les agents, vérifier les versions effectives et conserver les résultats du lot pilote puis de la généralisation.
8. Publier l'avis de manière coordonnée **avec la version corrigée**, comme prévu par SECURITY.md. Les détails d'exploitation et preuves sensibles ne sont pas publiés avant correction.

Les avertissements privés aux exploitants exposés et les notifications institutionnelles nécessaires ne doivent pas être bloqués par l'attente de l'avis public. Le contenu communiqué se limite aux informations utiles à la protection et suit les canaux convenus.

## 6. Version candidate ou certifiée et support 0.x

La politique « dernière version 0.x uniquement » crée une décision de maintenance à prendre avant de figer le candidat. Une version examinée puis dépassée par une nouvelle release ne doit pas devenir une branche sans correctifs tout en continuant à être promue pour son certificat.

Deux organisations sont à arbitrer : maintenir une branche de sécurité dédiée avec moyens et durée annoncés, ou suivre les versions courantes avec analyse d'impact et procédure de continuité adaptée. Le choix n'est pas décidé par ce document. Il doit être compatible avec les moyens de l'équipe, les engagements utilisateurs et la procédure CSPN **MAI-P-01 v1.1**.

Pour chaque correction touchant un candidat ou produit certifié, le dossier d'impact contient : version initiale et nouvelle, liste des changements, motivation, fonctions/menaces/hypothèses affectées, effets sur la cryptographie, nouveaux composants, tests réutilisés et rejoués, guides modifiés et artefacts concernés. Une évolution de version ne bénéficie pas automatiquement de l'ancienne certification, comme le rappelle la [FAQ ANSSI][FAQ].

Les vulnérabilités d'un produit certifié sont traitées avec le CCN conformément à **VUL-P-01 v1.0**, dont le catalogue courant et le canal officiel sont référencés dans [01](01-referentiel-et-livrables.md). Obtenir et lire cette version, convenir du chiffrement des échanges et inscrire les obligations et délais applicables au dossier : aucun délai de notification ANSSI n'est inventé ici. Les décisions de maintien, suspension ou nouvelle évaluation appartiennent aux acteurs compétents du schéma.

## 7. Fiches de crise relatives aux secrets et aux clés

Ces fiches décrivent les décisions à préparer. Elles ne garantissent pas que les mécanismes de rotation et d'invalidation sont déjà disponibles. Les lacunes sont reliées au [registre d'issues](14-registre-issues.md) et au [dossier cryptographique](04-mecanismes-cryptographiques.md). Avant toute rotation, identifier la portée, la dépendance des agents et le risque de perte de contrôle des postes.

### 7.1 Compte, session ou jeton d'opérateur compromis

- Isoler le compte affecté, préserver les traces et identifier organisations, clients OAuth et opérations récentes.
- Révoquer les sessions et jetons par les mécanismes réellement supportés ; vérifier les sessions persistantes et les autorisations déjà mises en file.
- En l'absence d'invalidation immédiate prouvée, appliquer une restriction réseau ou arrêter les fonctions concernées selon le plan d'exploitation.
- Réinitialiser les facteurs d'authentification, contrôler la récupération de compte et tester qu'un ancien accès est effectivement refusé.
- Examiner les postes administrés pendant la fenêtre d'exposition avant d'autoriser la reprise.

### 7.2 Clé de signature de jetons, secret interservices ou clé TLS compromis

- Clé de signature de jetons ou `BETTER_AUTH_SECRET` : appliquer la procédure [clés de jetons](../../exploitation/cles-de-jetons.md) (suppression de la clé, `SIGHUP`, contrôle, redémarrage si un usage frauduleux est possible).
- Identifier chaque consommateur, cache, racine de confiance et durée d'acceptation résiduelle.
- Bloquer les émissions et opérations sensibles concernées ; générer un nouveau secret dans l'environnement maîtrisé.
- Préparer l'ordre de bascule et la révocation de l'ancien secret. Un agent épinglant un certificat peut nécessiter un reprovisionnement contrôlé ; ne pas remplacer cette vérification par une acceptation TLS permissive.
- Vérifier les cas d'ancien jeton, ancienne clé et nouvelle connexion ; consigner les interruptions et les agents restant à traiter.
- Informer les exploitants concernés et apprécier l'impact sur le périmètre de certification.

### 7.3 Identité d'agent compromise

- Isoler la machine et son canal, vérifier ses actions et conserver les traces utiles sans réinjecter son contenu non fiable dans la console d'administration.
- Révoquer l'identité et les jetons d'enrôlement concernés. Si une reconnexion reste possible, appliquer la mesure compensatoire définie pour la passerelle.
- Réinstaller ou reprovisionner depuis une base de confiance, avec nouvelle identité et nouvelle autorisation d'enrôlement.
- Contrôler que l'ancienne identité ne retrouve ni accès, ni tâches, ni sessions ; vérifier les autres machines de l'organisation si elles ont pu être atteintes.

### 7.4 Clé de livraison, registre ou sauvegarde compromis

- Suspendre la diffusion de nouveaux artefacts et identifier les versions ou images potentiellement substituées.
- Préserver les preuves, vérifier les accès CI/registre et la provenance des sources avant de reconstruire.
- Changer les identifiants et clés touchés selon un plan séparant publication, signature et récupération ; ne pas considérer une nouvelle empreinte calculée sur un artefact suspect comme une preuve d'authenticité.
- Établir la procédure de remplacement des versions exposées et de mise à jour des racines de confiance, puis faire une recette sur un banc isolé.
- Si une clé de déchiffrement de sauvegarde est exposée, qualifier les données historiques concernées : une rotation future ne protège pas rétroactivement les copies déjà divulguées.

## 8. Clôture et amélioration

La clôture exige une preuve de disponibilité du correctif, les versions corrigées, les tests, le statut des instances connues, l'avis approuvé et le traitement du dossier d'impact. L'absence de réponse d'un exploitant n'est pas une preuve d'installation. Le registre conserve les destinataires à relancer.

Une revue proposée chaque trimestre examine délais réellement observés, défauts récurrents, couverture des variantes, correctifs non déployés et exceptions. Avant le dépôt CSPN, un exercice de table doit tester au minimum une clé de jeton compromise et une mise à jour d'agent à retirer. Le compte rendu, les responsables et les actions deviennent des preuves de mise en œuvre ; la seule existence de cette procédure ne suffit pas.

## Sources et pièces associées

- [SECURITY.md](../../../SECURITY.md) et [release.md](../../exploitation/release.md), au commit de référence.
- [01 — référentiel](01-referentiel-et-livrables.md), [04 — cryptographie](04-mecanismes-cryptographiques.md), [08 — recette](08-plan-evaluation-et-recette.md), [10 — livraison](10-configuration-et-livraison.md), [14 — issues](14-registre-issues.md), [15 — suivi](15-suivi-evaluation.md).
- [Catalogue officiel des documents CSPN][CAT] et [FAQ certification][FAQ], consultés le 4 décembre 2026.

[CAT]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/certification-de-produits/referentiel-dexigences-pour-la-certification/documents-applicables-certification-de-securite-de-premier-niveau/
[FAQ]: https://cyber.gouv.fr/offre-de-service/solutions-certifiees-et-qualifiees/comprendre-levaluation-de-securite/faq-qualification-certification/
