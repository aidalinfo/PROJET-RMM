# Plan d'évaluation préparatoire et de recette

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-TEST-001 |
| Révision / date | 0.1 — 4 décembre 2026 |
| État | Plan proposé ; les cas ci-dessous ne sont pas déclarés exécutés |
| Baseline | 1bdb78cfc7ba27d708d3f8c014b803f89af57077, version 0.9.0 |
| Pilotes proposés | Responsable tests et responsable sécurité ; CESTI indépendant pour l'évaluation officielle |

## 1. Nature des preuves disponibles

La revue a porté sur le code et les documents. Le statut GitHub [seve/gate du SHA étudié](https://seve.pulsemyit.fr/ui/proof?repo=projet-rmm&sha=1bdb78cfc7ba27d708d3f8c014b803f89af57077) est déclaré réussi le 4 décembre 2026 à 10:59:32 UTC. Les journaux détaillés de ce run n'ont pas été acquis pendant cette préparation : ce statut n'est pas assimilé à une nouvelle exécution des cas ci-dessous.

Des tests Rust/TypeScript et des recettes historiques existent. Les premiers démontrent une intention de vérification ; les secondes concernent leur version et leur environnement documentés. Les tests de ce plan doivent être rattachés aux artefacts candidats. Aucun résultat de test d'intrusion, aucun certificat et aucune réussite sur toutes les plateformes ne sont produits ici.

Conformément à CLAUDE.md, les tests du produit passent par Sève. Aucun contournement par une exécution locale de cargo ou par un déploiement client n'est prévu.

## 2. Banc reproductible

| Ressource | Besoin |
| --- | --- |
| Pile serveur | Hôte vierge, images/digests candidats, base dédiée, DNS et certificat représentatifs |
| Organisations | A et B, chacune avec groupes, machines, paquets, scripts, journaux et politiques distincts |
| Comptes | Owner, admin, technician, viewer dans A/B ; administrateur d'instance séparé ; compte retiré |
| Agents | Deux Windows x86_64 pour le profil proposé ; autres OS seulement si inclus ou nécessaires aux limites de périmètre |
| Réseaux | Segment autorisé, segment interdit, chemin proxy de confiance, accès interne contrôlé |
| Livraison | Artefact valide, copies de test altérées, autre version et mauvaise architecture ; clés de test exclusivement |
| Observabilité | Horloge commune, CPU/mémoire/disque, logs expurgés et collecte hors instance |
| Restauration | Seconde pile vierge, sauvegarde de test et clés conservées séparément |
| IA si retenue | Deux clients OAuth distincts représentant la même personne ; cette personne valide avec son compte dans la console depuis un poste hors contrôle IA ; poste distant de test isolé |
| Données | Fictives, identifiants non ambigus, aucun secret/client réel |

Les tests d'injection, de charge et de fichiers malformés sont conduits uniquement sur ce banc autorisé. Les détails d'une nouvelle vulnérabilité exploitable sont transmis dans le canal privé de SECURITY.md ; le suivi public décrit l'objectif du correctif et sa preuve.

## 3. Catalogue de tests à compléter et à exécuter

Chaque ligne exige un résultat constaté, pas simplement l'existence d'une assertion. Les paramètres précis, seuils et formats d'erreur seront arrêtés avant exécution.

| ID | Cas et préconditions | Résultat attendu / preuve | Support existant ou travail |
| --- | --- | --- | --- |
| TEST-01 | Réinstaller le paquet sur serveur et poste vierges par un tiers | Installation réussie depuis les seules fournitures ; versions et digests identiques | Guide installation, recette externe à refaire |
| TEST-02 | Comparer artefact reçu et manifeste ; copie altérée sur banc | Copie altérée refusée avant exécution ; preuve de provenance selon politique | tools/release, nouveau contrôle de signature |
| TEST-03 | Enrôler agent avec jeton valide/expiré/révoqué/épuisé | Seul cas valide accepté ; organisation et identité exactes ; audit | gateway/tests/handshake.rs, agent/tests/connection.rs |
| TEST-04 | Consommations concurrentes d'un jeton limité | Nombre maximal respecté et pas d'inscription croisée | Tests DB/gateway à enrichir |
| TEST-05 | Mauvaise empreinte serveur, faux serveur, message d'identité altéré | Arrêt avant session privilégiée ; aucun repli faible | agent/tests/connection.rs, protocol/handshake |
| TEST-06 | Rejouer une séquence de test signée dans une nouvelle session | Séquence ancienne refusée ; nonces et rôles liés | gateway/tests/handshake.rs |
| TEST-07 | Accès d'un compte local standard aux secrets, à la configuration et à l'exécutable agent | Lecture des secrets et modifications non autorisées refusées ; lecture normale du binaire public permise ; DACL/DPAPI réelles archivées | #16 et recettes Windows |
| TEST-08 | Authentification sans facteur requis, facteur invalide, récupération | Aucune session privilégiée au-dessous du niveau décidé | auth-hardening.spec.ts, nouveau profil MFA |
| TEST-09 | Réauthentification récente et session ancienne | Action sensible seulement après événement vérifié ; pas de fraîcheur artificielle | auth.ts, ai_actions.rs, tests à compléter |
| TEST-10 | Matrice 20 capacités x 4 rôles et gardes owner | Toutes permissions/refus conformes ; routes directes et console | roles.rs, fonctionnalites.rs, acces.rs, matrice-roles.spec.ts, member-admin.spec.ts, auth-hardening.spec.ts ; campagne sur artefacts candidats à faire |
| TEST-11 | Toutes ressources A/B par identifiants directs | Aucun accès inter-organisations ; statut et absence de fuite | c3_etancheite.rs, c3_http.rs, c3-console.spec.ts, #19 |
| TEST-12 | Transfert d'une machine portant des tâches et liens anciens | Aucune action/donnée de l'ancienne organisation délivrée après transfert | #2/#18 ; régression DB + planificateur + agent |
| TEST-13 | Retrait membre, rôle, session et consentement OAuth en activité | Nouvelles actions refusées et sessions fermées dans borne approuvée | Campagne REST/WebSocket/MCP nécessaire |
| TEST-14 | Désactivation machine pendant connexion et téléchargement | Toutes voies respectent l'état, y compris course en cours | #17/#18, machine_desactivee.rs |
| TEST-15 | Client hors CIDR avec en-têtes IP forgés | Refus proxy et application ; IPv4/IPv6 documentées | test-proxy.sh, tests IP, #9 |
| TEST-16 | Connexion via chaque écouteur et port interne ; inventaire des ports et IPC de l'agent | Routage exact, ports internes non publics, pas de confusion des plans ; absence d'écoute réseau entrante par l'agent selon S1, IPC locaux caractérisés par OS | Déploiement/banc réel et recette des agents |
| TEST-17 | Consentement bureau dans chaque mode, refus et expiration | Comportement conforme, arrêt tracé, pas de prise de contrôle résiduelle | desktop.rs, recettes OS |
| TEST-18 | Retrait de fonctionnalité pendant exécution/session | Arrêt toujours possible, état visible ; aucune nouvelle action interdite | #57, fonctionnalites.rs |
| TEST-19 | Opération de fichiers avec interruption et reprise | Intégrité, limites, attribution et permissions maintenues | fichiers.rs, agent/files, #7/#11/#29 |
| TEST-20 | Annulation/timeout de processus avec descendants sur OS retenus | Aucun descendant non autorisé conservé ; résultat final exact | #13/#14, recettes systèmes |
| TEST-21 | Mise à jour altérée, non signée, mauvaise clé, architecture/version | Refus avant remplacement, audit et agent encore joignable | update.rs + mécanisme de signature à réaliser |
| TEST-22 | Candidat qui ne démarre pas ou ne se reconnecte pas | Retour de récupération au binaire approuvé et état contrôlé | agent/tests/update.rs, recette SCM |
| TEST-23 | Retour à une version ancienne ou de mauvaise branche | Politique de fraîcheur et exception de secours explicites | Signature/version policy à compléter |
| TEST-24 | Demande IA attribuée à client OAuth A, accès par client B | Isolation conforme à l'approbation ; utilisateur seul insuffisant si décision lie le client | Nouveau contrôle client_id |
| TEST-25 | IA en session visuelle et approbation humaine | L'IA ne peut se donner de nouvelles autorisations ; poste d'approbation séparé | #49, revue de conception et recette contrôlée |
| TEST-26 | MCP désactivé : REST actions, OAuth, discovery, UI, sessions | Aucune fonction exclue utilisable ; autres fonctions non régressées | #56/#57, test global à ajouter |
| TEST-27 | Feedback/Stripe/Android exclus du profil | Pas de service ou ressource active résiduelle sans justification | #53/#59, Caddy et Nitro |
| TEST-28 | Actions et refus sensibles, impersonation comprise | Auteur réel, cible, organisation, paramètres utiles, début/fin et résultat | #6/#7/#24/#28/#29/#32/#58 |
| TEST-29 | Perte de DB, d'export ou saturation de journal | Comportement fail-closed/dégradé conforme à décision, alerte non silencieuse | tests d'échec à compléter |
| TEST-30 | Purge de rétention des audits et enregistrements | Seules données expirées concernées, exécution planifiée prouvée | #30 à revalider ; scheduler |
| TEST-31 | Limites d'enregistrement terminal et relecture | Taille/mémoire bornées, état de troncature et audit exacts | #51/#55, terminal_recordings.rs |
| TEST-32 | Volumes et fréquences de messages au-delà du nominal | Mémoire/CPU/disque bornés, autres agents servis, alertes | #3/#4/#5/#31/#59, load.rs |
| TEST-33 | Trames et images malformées, tailles limites | Refus avant allocation disproportionnée ; absence de crash privilégié | #15/#54, fuzzing de parsers proposé |
| TEST-34 | Cache JWKS, rotation et indisponibilité de console | Borne explicite d'acceptation d'ancienne clé et récupération sûre | Borne de 15 min, rotation à 90 jours, `SIGHUP`, jetons de 300 s au plus (ADR 0040) ; tests automatisés dans `server-auth/src/verifier.rs`, `server/tests/observabilite.rs` et `console/tests/integration/jwks-rotation.spec.ts` ; exercice du runbook à mener sur la configuration candidate |
| TEST-35 | Fichiers et contexte Docker contenant secrets de test | Aucun secret embarqué/consigné ; détection et refus | #37/#38, scan contexte/artefacts |
| TEST-36 | Construction depuis source non approuvée ou contexte non autorisé | Aucune clé de livraison remise et aucune publication autorisée | #10/#12/#40/#50, preuve configuration Sève |
| TEST-37 | Nouvelle vulnérabilité de dépendance sans commit produit | Veille la détecte ; exception expirée bloque selon politique | #41, workflow planifié à réaliser |
| TEST-38 | Sauvegarde valide au format 2 et quatre archives attendues | Chiffrement, signature, empreintes, clés séparées, pas de secret dans manifeste ; compatibilité du format 1 traitée séparément | backup/tests, guide sauvegarde |
| TEST-39 | Sauvegarde altérée, signature inconnue, état ancien | Refus ou décision de reprise explicitement contrôlée ; aucun démarrage automatique non validé | #34/#35 |
| TEST-40 | Restauration totale sur seconde pile vierge | Identité applicative serveur et paire clé/certificat TLS restaurées et vérifiées avant premier démarrage ; fichiers TLS externes rétablis si utilisés ; données cohérentes, agents reconnectés, accès anciens maîtrisés | E7/B3 ; recette externe |
| TEST-41 | Perte puis compromission simulées des clés de test | Procédures distinctes, rotation/réenrôlement, anciennes clés refusées selon borne | Dossier crypto, campagne nouvelle |
| TEST-42 | Changement d'arguments d'un paquet puis relance | Paramètres exécutés immuables ou versionnés, historique fidèle | #58 |
| TEST-43 | Revue des messages/logs/captures proxy | Aucun token, cookie, secret ou URL à capacité en clair | #20 et nouvelles routes APK |
| TEST-44 | Matrice Windows/Linux/macOS/Android réellement retenue | Aucune extrapolation entre OS ; helpers/consentement/signatures testés séparément | #44/#52/#60 et recettes OS |
| TEST-45 | Parcours complet à partir des seuls guides utilisateur | Opérateur peut identifier version, rôle, avertissements et procédures de secours | Relecture indépendante |
| TEST-46 | Revue du paquet final avec CESTI | Correspondance cible/artefacts/tests, écarts et décisions traçables | Procès-verbal de remise |

## 4. Fiche de résultat à utiliser

| Champ | Valeur |
| --- | --- |
| ID / révision du test | TEST-xx / à renseigner |
| Fonction et menace | FS-xx / T-xx |
| Issue | Lien précis |
| Sources et artefacts | SHA, digests, hashes |
| Banc | OS, matériel, configuration, jeu de données |
| Exécutant / témoin | Noms/fonctions et date |
| Préconditions | Droits, état du parc, secrets de test et quotas |
| Méthode | Étapes exactes dans la fiche d'exécution protégée si sensibles |
| Attendu | État, refus, durée et borne de ressources mesurables |
| Observé | À renseigner après exécution |
| Verdict | Réussi / échoué / bloqué / non exécuté |
| Preuves | Rapports, mesures et journaux expurgés, empreintes |
| Reprise | Correctif, nouveaux artefacts, date de contre-test |

Aucune case « réussi » ne doit être déduite d'un titre de test, d'un commentaire de code ou d'une ancienne issue fermée.

## 5. Séquence proposée

**Campagne A — contrôles critiques :** séparation A/B, signature/livraison, authentification, révocation, options désactivées et principaux contrôles locaux.

**Campagne B — résistance :** bornage, erreurs de décodage, audit, concurrence, courses et saturation contrôlée, avec seuils et métriques arrêtés avant essai.

**Campagne C — exploitation :** installation par tiers, sauvegarde, restauration, rotation de clés, mise à jour et reprise.

**Campagne D — gel :** contrôles complets sur les artefacts remis, revue de delta et archivage. Les essais indépendants du CESTI suivent sa propre stratégie.

## 6. Conditions de réussite d'une campagne interne

Toutes les fonctions revendiquées doivent disposer d'une preuve positive et de refus pertinents. Les issues bloquantes sont corrigées et contre-testées. Les résultats bloqués sont visibles et ne sont pas remplacés par « non applicable » sans décision de périmètre motivée. Les traces, outils et configurations permettent à un autre opérateur de répéter l'essai.

Cette campagne interne prépare le travail du laboratoire ; elle ne se substitue ni à son rapport technique d'évaluation ni à la décision ANSSI.
