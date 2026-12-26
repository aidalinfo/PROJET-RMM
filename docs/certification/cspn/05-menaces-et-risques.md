# Modèle de menaces et registre des risques

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-RISK-001 |
| Révision / date | 0.3 — 24 décembre 2026 (alignement sur la cible 0.2, DOS-02 / #63 ; entrées hostiles, DOS-07 / #73) |
| État | Analyse préparatoire à valider ; aucun atelier EBIOS formel revendiqué |
| Base | 6a971e719d633ace5fe35376e70370327f5880c9, version 0.17.20 |
| Pilote proposé | Responsable sécurité produit |

## 1. Méthode et périmètre

Le modèle suit les biens, acteurs, interfaces (I-xx) et fonctions de la [cible](02-cible-de-securite.md), §2 et §4 ; chaque menace y est reliée à ses acteurs, biens, interfaces, fonctions et hypothèses. Il examine les frontières navigateur/console, console/API, API/organisation, serveur/agent, agent/SYSTEM ou root, agent/session utilisateur, construction/distribution et sauvegarde/restauration.

Les priorités P0/P1/P2 sont des priorités de préparation : P0 doit être résolu ou formellement arbitré avant le gel ; P1 doit être traité avant remise si la fonction est dans le périmètre ; P2 suit la maintenance ou une variante. Elles ne constituent ni un CVSS ni un classement ANSSI. Une lecture statique établit une propriété du code, pas une exploitation réussie sur un déploiement.

## 2. Registre initial

| Risque | Scénario de sécurité à éprouver | Impact redouté | Mesures existantes | Travail restant / priorité |
| --- | --- | --- | --- | --- |
| R-01 / T-01 | Compte opérateur compromis (I-01, I-05) | Commandes sur parc et fuite de données | TOTP disponible, imposé à aucun rôle mais exigible compte par compte (ADR 0038) ; 3 tentatives par 10 s ; listes IP | Profil retenu par l'humain (DS-05) : second facteur pour tous les comptes, preuve pour l'administration et les actions de masse, récupération à deux personnes ; **à développer** (#68) ; P0 |
| R-02 / T-02 | Tâche créée avant transfert de machine (I-04, I-12) | Action d'une ancienne organisation sur un nouveau client | OrgScope ; au transfert, commandes et cibles en cours closes dans la même transaction ; test C3 dédié | Preuve sur artefact, cas manquants de C3 (#152, #295) ; P0 |
| R-03 / T-03 | Faux serveur ou faux agent, rejeu (I-02, I-06) | Détournement du canal de commande | TLS 1.3 sans certificat client, épinglage du certificat DER, signatures Ed25519 sur nonces frais ; autre limite connue, détail en accès restreint | Vecteurs protocole, rejeu au niveau gateway, rotation et réenrôlement (#70) ; P1 |
| R-04 / T-04 | Droits retirés mais session ou jeton conservé (I-01, I-04, I-06) | Action après révocation | JWT de 300 s + 10 s de tolérance ; sessions de relais à échéance, renouvelées par un jeton neuf revérifié ; fonctionnalité coupée : sessions fermées | Approuver et mesurer la borne de 310 s, y compris OAuth et sessions web (#67) ; P0 |
| R-05 / T-05 | Artefact différent de celui approuvé (I-06, I-21, I-22) | Exécution privilégiée d'un logiciel altéré | Binaire Windows signé Authenticode à la livraison. Mise à jour automatique : SHA-256 et taille fournis par le serveur, TLS épinglé, essai et retour arrière ; aucune signature vérifiée par l'agent, aucun anti-retour de version (constat sur la 0.17.20). Depuis la 0.17.25, l'agent vérifie une signature Ed25519 détachée avant le téléchargement ([ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md)) ; toujours aucun anti-retour de version ; pas encore essayé sur un vrai poste | Choix DS-03 par délégation : signature vérifiée à l'installation (H-12) et mise à jour automatique coupée. Coupure retenue par l'humain : réglage de l'agent et retrait des routes du serveur (DS-06), **à développer** (RES-17) ; origine des builds #12/#75, isolation de l'étape de signature #291 ; P0 |
| R-06 / T-06 | Processus local interagit avec le service ou son assistant | Capture, injection ou élévation de privilèges | Processus séparés, ACL du répertoire d'installation, trames de l'assistant filtrées par liste fermée | #11/#287/#299 pour Windows ; #52/#60/#314 pour les OS exclus ; tester chaque OS retenu ; P1 |
| R-07 / T-07 | Attribution incorrecte ou disparition de traces | Impossibilité d'établir la responsabilité | Audit transactionnel dans le cœur, administrateur réel inscrit comme acteur des actions Better Auth faites sous usurpation, méta-test des chemins audités | Export indépendant et modèle de confiance (#77) ; P1 |
| R-08 / T-08 | Entrée disproportionnée sur gateway ou relais | Indisponibilité serveur ou parc | Admission, lecture anonyme, inventaire, audit et files du relais bornés ; corps de la console bornés | Bornes par session remises à neuf à la reconnexion (#284), relais (#283, #286) ; seuils, essais et harnais de fuzzing au [plan d'évaluation](08-plan-evaluation-et-recette.md), § 7 ; campagne longue et saturation contrôlée non jouées, points à décider suivis en accès restreint (#73) ; P1 |
| R-09 / T-09 | Interface contrôlée par une IA également utilisée pour approuver | Approbation sans séparation réelle du contrôle | Validation humaine de moins de 15 minutes ; demande liée au client OAuth (#66) ; console gelée pendant un dépannage visuel | Preuve de second facteur (#68), portée multi-organisations du jeton (#293) ; P0 si IA retenue |
| R-10 / T-10 | Fuite de configuration dans un contexte de construction | Perte de secrets | Fichiers .env ignorés, secrets BuildKit, analyse de secrets à chaque contrôle | Vérification d'images et de journaux, #38, #291 ; P1 |
| R-11 / T-10 | Restauration d'un état ancien ou non vérifié | Retour de droits, clés ou version vulnérables | age, signature du manifeste, âge maximal de 30 jours, confirmation des images sans signature | Registre externe de fraîcheur, #301, recette de reprise (#79) ; P1 |
| R-12 / T-11 | Option annoncée coupée mais interface encore ouverte (I-01, I-04) | Surface d'attaque hors cible | `/mcp` absent et OAuth en 404 sans `RMM_MCP_RESOURCE` ; fonctionnalités refusées à l'exécution ; Stripe en 404 | Profil `RMM_PROFILE=cspn` retenu par l'humain (DS-04), **à développer** : routes et exemptions statiques Android, Stripe et formulaires, refus des agents autres que Windows x86_64, invalidation des accès antérieurs (RES-07, #65) ; routes de mise à jour d'agent (DS-06, RES-17) ; catalogue Better Auth sur artefact (RES-05) ; P0 |
| R-13 / T-02 | Compte applicatif altère le journal ou un autre schéma | Compromission transversale console/serveur | Trois rôles de connexion ; `rmm-server` sans accès aux comptes (ADR 0031) ; PostgreSQL dans le produit évalué (DS-02, par délégation) | Rôle console propriétaire de la base #194, pose des rôles #300 ; correctifs du moteur (#80) ; export de traces ; P1 |
| R-14 / T-01 | Script tiers exécuté dans le contexte console | Compromission d'une session administrateur | Feedback désactivé sans configuration ; HSTS, anti-encadrement et CSP partielle sur toutes les réponses | #53 ; CSP sans `script-src` (RES-11) ; P1 |
| R-15 / T-05 | Vulnérabilité nouvelle dans dépendance inchangée | Parc exposé entre deux commits | Audit non caché à la gate, audit planifié, Trivy bloquant sur `CRITICAL` | SBOM par cible (#74), triage et publication d'avis (#80) ; P1 |
| R-16 / T-11 | Réemploi d'un ancien résultat de test pour nouvelle version | Garantie documentaire infondée | Verrous de dépendance, CI Sève | Archivage des entrées/cache, rapports datés, recettes exactes et revue de delta ; P0 |
| R-17 / T-07 | Suppression ou réécriture de traces par le rôle SQL applicatif (I-08) | Perte d'attribution | Déclencheur contre `UPDATE` ; purge réservée au planificateur | Rôles membres du propriétaire des tables, qui peut retirer ce déclencheur (ADR 0031) ; autre limite connue, détail en accès restreint ; export #77 ; P1 |
| R-18 / T-06 | Processus local qui se fait passer pour l'assistant de bureau (I-14) | Injection d'entrées ou capture en session | DACL `SYSTEM`, instance unique, clients distants refusés, PID vérifié | Aucun test automatisé du PID ni de la DACL ; recette Windows réelle (RES-06) ; P1 |
| R-19 / T-03 | Clé d'identité d'agent copiée par un administrateur local ou un processus `SYSTEM` (I-17) | Usurpation d'un agent depuis une autre machine | DPAPI portée `SYSTEM`, ACL du répertoire d'état | Clé exportable par construction ; détection, révocation de machine et réenrôlement (#70) ; P2 |
| R-20 / T-01 | Enregistrement dynamique public de clients OAuth (I-01) | Clients trompeurs présentés à l'écran de consentement | Fermé (404) quand le MCP est coupé ; sinon origines de redirection limitées, consentement explicite, liste d'IP de chaque organisation, limites de débit | Preuve de fermeture sur artefact (#65) ; revue de l'écran de consentement si MCP retenu ; P1 |
| R-21 / T-11 | Interfaces commerciales ajoutées à la console : formulaires publics, onboarding, signature, registres, inscription libre (I-01, I-11) | Surface publique et flux sortants hors cible | Coupées par défaut ; 503 ou 404 ; origine, preuve de travail, débit et taille bornés | Exclues du profil par l'humain (DS-04), sauf l'inscription libre, apparue ensuite : non confirmée ; fermeture à développer et à prouver (RES-07, RES-15, #65) ; #305 ; P0 |

## 3. Limites de confiance qui doivent rester explicites

Un administrateur de l'hôte peut accéder à la mémoire et aux données du serveur ; un administrateur local d'un poste peut lire la clé d'identité de son agent. L'audit en base ne prouve donc pas à lui seul une non-répudiation contre cet administrateur. Une trace exportée hors de son domaine de contrôle apporte une garantie distincte à spécifier.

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
