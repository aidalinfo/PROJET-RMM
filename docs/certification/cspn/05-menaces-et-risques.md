# Modèle de menaces et registre des risques

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-RISK-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Analyse préparatoire à valider ; aucun atelier EBIOS formel revendiqué |
| Base | 1bdb78cfc7ba27d708d3f8c014b803f89af57077, version 0.9.0 |
| Pilote proposé | Responsable sécurité produit |

## 1. Méthode et périmètre

Le modèle suit les biens, acteurs et fonctions de la [cible](02-cible-de-securite.md). Il examine les frontières navigateur/console, console/API, API/organisation, serveur/agent, agent/SYSTEM ou root, agent/session utilisateur, construction/distribution et sauvegarde/restauration.

Les priorités P0/P1/P2 sont des priorités de préparation : P0 doit être résolu ou formellement arbitré avant le gel ; P1 doit être traité avant remise si la fonction est dans le périmètre ; P2 suit la maintenance ou une variante. Elles ne constituent ni un CVSS ni un classement ANSSI. Une lecture statique établit une propriété du code, pas une exploitation réussie sur un déploiement.

## 2. Registre initial

| Risque | Scénario de sécurité à éprouver | Impact redouté | Mesures existantes | Travail restant / priorité |
| --- | --- | --- | --- | --- |
| R-01 / T-01 | Compte opérateur compromis | Commandes sur parc et fuite de données | TOTP disponible, limites de connexion, listes IP | Profil MFA et réauthentification, récupération, preuve de facteur ; P0 |
| R-02 / T-02 | Tâche créée avant transfert de machine | Action d'une ancienne organisation sur un nouveau client | OrgScope et transfert tracé | Revalider #2 et #18, invalider tâches et accès devenus incompatibles ; P0 |
| R-03 / T-03 | Faux serveur ou faux agent, rejeu | Détournement du canal de commande | TLS épinglé, signatures Ed25519, nonces | Vecteurs protocole, secrets/rotation/compromission et réenrôlement ; P1 |
| R-04 / T-04 | Droits retirés mais session ou jeton conservé | Action après révocation | TTL JWT court, relectures MCP partielles | Fixer borne explicite pour REST, OAuth, terminal, visuel et transferts ; P0 |
| R-05 / T-05 | Artefact différent de celui approuvé | Exécution privilégiée d'un logiciel altéré | SHA-256, manifests, TLS, version cohérente | Signature indépendante des agents, chaîne de publication, #12/#39/#40/#50 ; P0 |
| R-06 / T-06 | Processus local interagit avec le service ou son assistant | Capture, injection ou élévation de privilèges | Processus séparés et restrictions locales variables | #11/#13/#14/#15/#16/#52/#60 ; tester chaque OS retenu ; P1 |
| R-07 / T-07 | Attribution incorrecte ou disparition de traces | Impossibilité d'établir la responsabilité | Audit transactionnel dans le cœur | #6/#7/#24/#28/#29/#30/#32/#55/#58 ; export indépendant et modèle de confiance ; P1 |
| R-08 / T-08 | Entrée disproportionnée sur gateway ou relais | Indisponibilité serveur ou parc | Délais, quotas et plusieurs tests de robustesse | #3/#4/#5/#31/#51/#54/#59 ; mesurer bornes mémoire/CPU/disque ; P1 |
| R-09 / T-09 | Interface contrôlée par une IA également utilisée pour approuver | Approbation sans séparation réelle du contrôle | Demandes et règles d'approbation | #49, liens client OAuth/action, coupure complète #56/#57 ; P0 si IA retenue |
| R-10 / T-10 | Fuite de configuration dans un contexte de construction | Perte de secrets | Fichiers .env ignorés, secrets BuildKit | #37, analyse de secrets #38, vérification d'images et logs ; P1 |
| R-11 / T-10 | Restauration d'un état ancien ou non vérifié | Retour de droits, clés ou version vulnérables | age et signature du manifeste | #34/#35, registre externe de fraîcheur et procédure de reprise ; P1 |
| R-12 / T-11 | Option annoncée coupée mais interface encore ouverte | Surface d'attaque hors cible | Variables d'activation et interrupteurs par organisation | Inventaire des routes effectives, fail-closed, OAuth/Android ; P0 |
| R-13 / T-02 | Compte applicatif altère le journal ou un autre schéma | Compromission transversale console/serveur | Rôle non superutilisateur et schémas séparés | Rôle propriétaire commun #22 ; séparer runtime/migrations et export de traces ; P1 |
| R-14 / T-01 | Script tiers exécuté dans le contexte console | Compromission d'une session administrateur | Feedback facultatif | #53 et #23 ; profil sans script tiers, en-têtes et contrôle de ressources ; P1 |
| R-15 / T-05 | Vulnérabilité nouvelle dans dépendance inchangée | Parc exposé entre deux commits | Audit non caché à la gate | Veille planifiée #41, SBOM par cible, triage et publication d'avis ; P1 |
| R-16 / T-11 | Réemploi d'un ancien résultat de test pour nouvelle version | Garantie documentaire infondée | Verrous de dépendance, CI Sève | Archivage des entrées/cache, rapports datés, recettes exactes et revue de delta ; P0 |

## 3. Limites de confiance qui doivent rester explicites

Un administrateur de l'hôte peut accéder à la mémoire et aux données du serveur. L'audit en base ne prouve donc pas à lui seul une non-répudiation contre cet administrateur. Une trace exportée hors de son domaine de contrôle apporte une garantie distincte à spécifier.

Le service agent est conçu pour exécuter des opérations privilégiées autorisées. Le risque principal ne se résume pas à « peut exécuter une commande » : il faut vérifier qui autorise l'action, sur quelle organisation et machine, avec quelles données, pendant quelle durée et après quel retrait de droit.

Une compromission du serveur peut déjà permettre des actions d'administration. La signature de mise à jour ne rend pas un serveur compromis inoffensif ; elle réduit un risque distinct de substitution d'artefact et donne une origine éditeur vérifiable. Les propriétés à revendiquer doivent respecter cette différence.

Les agents IA et les données qu'ils lisent ne sont pas une autorité de sécurité. Les refus, limites et approbations reposent sur du code déterministe. Une approbation affichée sur un poste dont l'IA contrôle le clavier ne constitue pas une séparation fiable à elle seule.

## 4. Traitement et acceptation

Pour chaque risque retenu, ouvrir ou réutiliser une issue avec : responsable, bien et fonction concernés, version affectée, conditions nécessaires, preuve statique, résultat dynamique encore inconnu, mesure choisie, test négatif, résultat attendu et lien de correction.

Un risque est accepté seulement par une personne identifiée, pour un périmètre et une durée précis, avec une mesure compensatoire vérifiable. « Faible » dans une issue ancienne n'est pas une décision d'acceptation du risque pour la cible CSPN.

| Champ d'une décision | Valeur à enregistrer |
| --- | --- |
| ID risque / issue | R-xx et lien GitHub |
| Décision | Corriger / éviter / transférer / accepter sous conditions |
| Justification | Usage réel, attaquant, propriétés préservées et non préservées |
| Compensations | Configuration, surveillance, délai ou restriction de rôle précis |
| Validateur | Nom et fonction, date |
| Durée | Date de réexamen et déclencheurs anticipés |
| Preuve | Révision du code, artefact, rapport de test, configuration |
| Impact CSPN | Fonction retirée/maintenue, changement de cible à discuter avec CESTI |

## 5. Validation proposée

Conduire une revue avec le produit, l'exploitation, un mainteneur agent, un mainteneur serveur et le responsable sécurité. Rejouer au minimum les scénarios inter-organisations, révocation en cours d'opération, restauration après compromission, livraison altérée et désactivation de l'IA. Faire consigner les décisions dans le dossier, puis les soumettre au laboratoire. Les résultats restent à produire : ce document n'en invente aucun.
