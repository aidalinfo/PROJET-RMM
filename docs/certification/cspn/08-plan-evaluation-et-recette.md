# Plan d'évaluation préparatoire et de recette

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-TEST-001 |
| Révision / date | 0.2 — 25 décembre 2026 (résistance aux entrées hostiles, DOS-07 / #73) |
| État | Plan proposé ; les cas ci-dessous ne sont pas déclarés exécutés |
| Baseline | 1bdb78cfc7ba27d708d3f8c014b803f89af57077, version 0.9.0 ; § 7 : bfcb49951ae954f4aa7d59c9f726fbae4e844578, version 0.17.20 |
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

Chaque ligne exige un résultat constaté, pas simplement l'existence d'une assertion. Le classement de chaque cas, ses tests et son résultat sont tenus dans [20](20-preuves-et-couverture.md). Les paramètres précis, seuils et formats d'erreur seront arrêtés avant exécution.

| ID | Cas et préconditions | Résultat attendu / preuve | Support existant ou travail |
| --- | --- | --- | --- |
| TEST-01 | Réinstaller le paquet sur serveur et poste vierges par un tiers | Installation réussie depuis les seules fournitures ; versions et digests identiques | Protocole [21](21-essai-installation-et-reprise.md), partie A ; [répétition de l'éditeur](../../recette/installation-reprise-banc-local.md) ; essai par un tiers à faire |
| TEST-02 | Comparer artefact reçu et manifeste ; copie altérée sur banc | Copie altérée refusée avant exécution ; preuve de provenance selon politique | `tools/release/paquet-livraison.mjs` (`verifier`, `signatures`), tests sur pièces synthétiques ; à jouer sur le paquet candidat |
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
| TEST-21 | Mise à jour altérée, non signée, mauvaise clé, architecture/version | Refus avant remplacement, audit et agent encore joignable | update.rs + mécanisme de signature (réalisé depuis la 0.17.25, [ADR 0044](../../adr/0044-signature-detachee-des-mises-a-jour.md) ; cas non exécuté sur un artefact candidat) |
| TEST-22 | Candidat qui ne démarre pas ou ne se reconnecte pas | Retour de récupération au binaire approuvé et état contrôlé | agent/tests/update.rs, recette SCM |
| TEST-23 | Retour à une version ancienne ou de mauvaise branche | Politique de fraîcheur et exception de secours explicites | Signature/version policy à compléter |
| TEST-24 | Demande IA attribuée à client OAuth A, accès par client B | Isolation conforme à l'approbation ; utilisateur seul insuffisant si décision lie le client | Nouveau contrôle client_id |
| TEST-25 | IA en session visuelle et approbation humaine | L'IA ne peut se donner de nouvelles autorisations ; poste d'approbation séparé | #49, revue de conception et recette contrôlée |
| TEST-26 | MCP désactivé : REST actions, OAuth, discovery, UI, sessions | Aucune fonction exclue utilisable ; autres fonctions non régressées | #56/#57, test global à ajouter |
| TEST-27 | Feedback/Stripe/Android exclus du profil | Pas de service ou ressource active résiduelle sans justification | #53/#59, Caddy et Nitro |
| TEST-28 | Actions et refus sensibles, impersonation comprise | Auteur réel, cible, organisation, paramètres utiles, début/fin et résultat | #6/#7/#24/#28/#29/#32/#58 |
| TEST-29 | Perte de DB, d'export ou saturation de journal | Comportement fail-closed/dégradé conforme à décision, alerte non silencieuse | tests d'échec à compléter |
| TEST-30 | Purge de rétention des audits et enregistrements | Seules données expirées concernées, exécution planifiée prouvée | #30 à revalider ; scheduler |
| TEST-31 | Limites d'enregistrement terminal et relecture | Taille/mémoire bornées, état de troncature et audit exacts | #51/#55, #283, terminal_recordings.rs ; § 7 |
| TEST-32 | Volumes et fréquences de messages au-delà du nominal | Mémoire/CPU/disque bornés, autres agents servis, alertes | #3/#4/#5/#31/#59, #284, load.rs ; protocole de saturation au § 7.6, non joué |
| TEST-33 | Trames et images malformées, tailles limites | Refus avant allocation disproportionnée ; absence de crash privilégié | #15/#54, harnais de fuzzing du § 7.3 |
| TEST-34 | Cache JWKS, rotation et indisponibilité de console | Borne explicite d'acceptation d'ancienne clé et récupération sûre | Borne de 15 min, rotation à 90 jours, `SIGHUP`, jetons de 300 s au plus (ADR 0040) ; tests automatisés dans `server-auth/src/verifier.rs`, `server/tests/observabilite.rs` et `console/tests/integration/jwks-rotation.spec.ts` ; exercice du runbook à mener sur la configuration candidate |
| TEST-35 | Fichiers et contexte Docker contenant secrets de test | Aucun secret embarqué/consigné ; détection et refus | #37/#38, scan contexte/artefacts |
| TEST-36 | Construction depuis source non approuvée ou contexte non autorisé | Aucune clé de livraison remise et aucune publication autorisée | #10/#12/#40/#50 ; preuve attendue de l'exploitant de Sève ([10](10-configuration-et-livraison.md) § 9), essai non tenté |
| TEST-37 | Nouvelle vulnérabilité de dépendance sans commit produit | Veille la détecte ; exception expirée bloque selon politique | #41, `.seve/workflows/audit-quotidien.yml` (dépendances) ; analyse des images chaque nuit, informative |
| TEST-38 | Sauvegarde valide au format 2 et quatre archives attendues | Chiffrement, signature, empreintes, clés séparées, pas de secret dans manifeste ; compatibilité du format 1 traitée séparément | backup/tests, guide sauvegarde ; protocole [21](21-essai-installation-et-reprise.md), B1 à B4 |
| TEST-39 | Sauvegarde altérée, signature inconnue, état ancien | Refus ou décision de reprise explicitement contrôlée ; aucun démarrage automatique non validé | #34/#35, corrigées ; protocole [21](21-essai-installation-et-reprise.md) § 4.1 |
| TEST-40 | Restauration totale sur seconde pile vierge | Identité applicative serveur et paire clé/certificat TLS restaurées et vérifiées avant premier démarrage ; fichiers TLS externes rétablis si utilisés ; données cohérentes, agents reconnectés, accès anciens maîtrisés | E7/B3 ; protocole [21](21-essai-installation-et-reprise.md), B5 à B15 ; essai par un tiers à faire |
| TEST-41 | Perte puis compromission simulées des clés de test | Procédures distinctes, rotation/réenrôlement, anciennes clés refusées selon borne | Dossier crypto ; protocole [21](21-essai-installation-et-reprise.md), C6, C9 et C10 |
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

## 7. Résistance aux entrées hostiles : seuils, essais et protocole (DOS-07 / #73)

Relevé du 24 décembre 2026 sur `bfcb49951ae954f4aa7d59c9f726fbae4e844578` (version 0.17.20), complété des essais de #73 ; bornes relues le 25 décembre 2026 sur `ceee0648` (version 0.17.24), où seules celles de la console ont changé. **Lu** : borne vue dans le code. **Testé** : un essai automatique provoque le dépassement et constate le refus, souvent avec un réglage réduit ; la valeur par défaut elle-même est lue. **Mesuré** : une valeur a été relevée pendant une exécution. Les cas TEST-31 à TEST-33 restent à jouer sur les artefacts candidats : ce chapitre n'en déclare aucun réussi.

### 7.1 Seuils par entrée

| Entrée | Taille et mémoire | Fréquence, concurrence, durée | État |
| --- | --- | --- | --- |
| Agent, avant authentification | 64 Kio lus au plus ; en-tête PROXY v2 : 16 octets et bloc de 512 au plus | 1 024 connexions non admises, 32 admissions simultanées, 5 s par étape, 15 s en tout | Testé : taille lue, places et leur libération (`admission.rs`), en-tête (`proxy_protocol.rs`). Lu : délai par étape |
| Agent, session admise | Contrôle : 4 Mio par trame, refusée avant analyse ; textes et listes bornés (`limits.rs`) | 256 messages puis 64/s ; 8 Mio puis 1 Mio/s ; audit 30 puis 1 toutes les 10 s ; 32 trames illisibles, puis coupure ; battement 30 s, 3 manqués | Testé : inventaire, audit, débit, trames illisibles (`bornes_session.rs`), battement (`handshake.rs`), taille des trames (`entrees_hostiles.rs`). Bornes par session : #284 |
| Relais, ouverture | Premier message : 32 Kio lus au plus, 4 096 octets admis | Jeton 60 s, premier message 10 s, 512 connexions HTTP | Testé : premier message démesuré, jambes muettes (`relais_admission.rs`), places de téléchargement (`telechargements.rs`). Lu : jeton de 60 s |
| Relais, session (terminal, fichiers, bureau) | 8 Mio par trame ; arriéré d'un spectateur : 1 024 trames ou 8 Mio | 256 sessions, dont 32 par organisation ; 8 spectateurs ; spectateur 256 Kio/s et 500 trames/s ; agent 8 Mio/s ; inactivité 1 h ; durée 8 h | Testé : sessions par organisation, spectateur lent, inactivité, durée (`crates/server-relay/src/tests.rs`), contenu des trames (`leg.rs`). Lu : 256 sessions, 8 spectateurs, débits |
| Fichiers | Morceau 256 Kio, transfert 8 Gio, liste 5 000 entrées ou 1 Mio, chemin 4 096 octets, nom 255 | 64 Mio/s | Formats testés ; transfert de 8 Gio et débit lus |
| Images du bureau | En-tête de 24 octets ; 4 096 tuiles ; tuile contenue dans l'image ; décodage serveur : 80 millions de pixels | Débit de la session | Testé : `frame.rs`, `images_hostiles.rs` |
| Tube de l'assistant (agent) | 8 Mio par trame, longueur contrôlée avant allocation ; liste fermée de trames | Démarrage 20 s ; journal : 1 024 octets par ligne, 60 lignes par minute | Testé : longueur (`framing.rs`, `tube_hostile.rs`), trames admises et journal (`desktop_helper.rs`). Lu : démarrage |
| API opérateur | Page de 200 éléments ; script de 256 Kio ; sortie de 1 Mio par machine, 8 Mio par réponse ; corps MCP de 512 Kio | En-têtes 30 s, requête 60 s ; MCP : 120 appels par minute ; 1 000 machines par tâche | Délais testés (`operator.rs`) ; reste lu |
| Console | Corps d'authentification 64 Kio, routes JSON 16 Kio, webhook et retour de signature 1 Mio | Limitation des tentatives de connexion ; liens de réinitialisation : 3 par 10 min, par administrateur et par personne visée | Testé : corps (`body-limit.spec.ts`), liens de réinitialisation (`member-admin.spec.ts`). Lu : tentatives de connexion |
| Audit | Refus d'autorisation : 10 par minute, organisation, acteur et action, puis comptés ; 10 000 clés en mémoire | Rétention de 365 jours par défaut (`RMM_AUDIT_RETENTION_DAYS`) | Testé : `denials.rs` ; volume sur disque non mesuré |
| Enregistrements de terminal | Sortie 20 Mio, saisies 4 Mio par session ; file de 4 096 trames ou 16 Mio | Écriture toutes les 2 s ou 64 Kio ; clôture 10 s | Testé : plafonds de sortie et de saisie, file saturée (`crates/server-relay/src/tests.rs`). Lu : rythme d'écriture, clôture. Reliquat : #283 |
| PostgreSQL | Mémoire du conteneur : 2 Gio | 10 connexions par défaut (`RMM_DB_MAX_CONNECTIONS`), attente de 10 s | Lu |
| Conteneurs | `rmm-server` 2 Gio, console 1 Gio, Caddy 512 Mio ; 512 processus chacun | — | Lu (`deploy/compose/docker-compose.yml`) |

Cet inventaire n'est pas exhaustif ; les points qui demandent une décision sont suivis en accès restreint, selon `SECURITY.md`.

### 7.2 Corrections antérieures et leurs essais

| Issue | Correctif | Essai de refus |
| --- | --- | --- |
| #3, #4, #5 | `5d2b8e2` | `admission.rs`, `bornes_session.rs` (gateway) |
| #15 | `8c92ba9` | `une_trame_forgee_par_l_assistant_ferme_la_session`, `le_journal_de_l_assistant_est_borne_et_assaini` |
| #31, #59 | `81d0b1b` | `les_refus_en_rafale_sont_audites_dans_une_limite` ; liens de téléchargement : `installeurs.rs` |
| #51, #54 | `680481bc` | `au_plafond_des_saisies_la_session_est_fermee_et_rien_ne_passe_sans_trace`, `une_tuile_au_jpeg_demesure_est_refusee_avant_decodage` |
| #283, #284, #286 | Ouvertes au 25 décembre 2026 | À contre-tester après correction |

### 7.3 Harnais de fuzzing

Le harnais (`crates/protocol/tests/fuzz/mod.rs`) altère un corpus synthétique écrit dans les essais : bits, octets, coupes, répétitions, valeurs limites, croisements. Il n'ajoute aucune dépendance, n'ouvre aucun réseau et ne contient aucune donnée réelle. Il n'est pas guidé par la couverture : libFuzzer demande une chaîne Rust `nightly`, que le dépôt n'utilise pas.

| Cible | Essai | Vérifie, outre l'absence de panique |
| --- | --- | --- |
| Messages de contrôle, poignée de main, trames du relais, images, contrôles de bureau et de fichiers, chemins | `crates/protocol/tests/entrees_hostiles.rs` | Mémoire allouée sous un plafond fixe ; trame trop grande refusée sans allocation |
| Tube de l'assistant | `crates/desktop/tests/tube_hostile.rs` | Longueur contrôlée avant allocation |
| En-tête PROXY v2 | `crates/server-gateway/src/proxy_protocol.rs` | Même verdict à la lecture et à l'analyse |
| Contrôle des trames d'une jambe | `crates/server-relay/src/leg.rs` | Trame admise conforme au sens et au type de session |
| Images décodées par le serveur | `crates/server-relay/tests/images_hostiles.rs` | Image dans les bornes ; reprise sur image clé après chaque refus |

- **Passe courte** : graine fixe, dans les tests Rust de chaque contrôle.
- **Campagne longue** : `seve ci dispatch fuzz.yml`, cinq minutes par cible, graine tirée de l'horloge et écrite au journal. `RMM_FUZZ_SEED` rejoue la même suite d'entrées.

Défaut trouvé pendant l'étude et corrigé avec son essai : le découpage d'un chemin Windows dont le premier dossier commence par une lettre accentuée (`crates/protocol/src/files/path.rs`).

### 7.4 Files, reprise et équité

| Propriété | Essai |
| --- | --- |
| Des connexions muettes ne retardent pas un agent légitime | `des_connexions_muettes_ne_retardent_pas_une_poignee_de_main` |
| Les places se libèrent après refus | `le_plafond_des_connexions_en_cours_d_admission_est_tenu_puis_libere`, `des_refus_gardes_ouverts_ne_tiennent_pas_les_places_de_telechargement` |
| Une organisation n'épuise pas le relais des autres | `une_organisation_ne_peut_pas_epuiser_le_relais_des_autres` |
| Un spectateur lent ne gêne ni l'agent ni les autres | `un_spectateur_trop_lent_est_deconnecte_sans_gener_les_autres`, `un_spectateur_qui_ne_lit_plus_ne_retient_pas_le_flux_de_l_agent` |
| Une file ou une base en échec n'arrête pas la session | `file_saturee_la_session_n_attend_pas_et_l_enregistrement_est_tronque`, `base_en_echec_la_session_continue_et_l_enregistrement_est_tronque` |

L'équité entre organisations n'est éprouvée que sur les sessions de relais. L'admission des agents et le pool PostgreSQL sont communs à l'instance.

### 7.5 Exécutions

| Exécution | Contenu | Résultat |
| --- | --- | --- |
| Run Sève `r_lrffapbiir09s63a`, 24 décembre 2026, instantané `d7d1d8c` sur base `bfcb4995` | Clippy Linux et Windows, tests Rust, tests sur PostgreSQL jetable | Vert ; les neuf cibles de fuzzing en passe courte, les essais de refus du § 7.2 et `load.rs` y sont compris |
| Campagne longue `fuzz.yml` | Neuf cibles, cinq minutes chacune | **Non jouée** : le workflow se lance depuis une branche publiée, donc après intégration |

Limites : exécution sur Linux seulement, le code Windows étant compilé mais pas exécuté ; aucune durée, mémoire ou CPU relevée par ce run n'est retenue comme mesure ; instantané de tâche, pas artefact candidat.

### 7.6 Saturation contrôlée : protocole, non joué

**Aucune saturation n'a été jouée.** Un job de CI partage sa machine : ses mesures de CPU, de mémoire et de disque ne prouveraient rien. `load.rs` y vérifie seulement que 100 agents simulés se connectent en moins de 60 s et se reconnectent en moins de 120 s.

- **Banc** : pile Compose du profil candidat sur une machine jetable et isolée, sans accès sortant ; organisations A et B ; un agent Windows témoin et un opérateur témoin dans B ; charge émise depuis une seconde machine. Jamais la production, la préproduction, un parc réel ni un service tiers.
- **Mesures** : toutes les 5 s, CPU, mémoire et disque de chaque conteneur, taille de la base, connexions ouvertes ; côté témoins, battement de l'agent et durée d'une lecture et d'une commande de l'opérateur.
- **Déroulé** : 10 min au repos, 15 min de charge, 15 min de retour, chaque scénario seul, trois fois.

| Scénario | Charge |
| --- | --- |
| S1 | 2 000 connexions muettes sur l'écouteur des agents |
| S2 | 100 agents de A au débit maximal admis, avec trames illisibles et reconnexions |
| S3 | 32 sessions de relais de A au débit maximal, spectateurs qui ne lisent plus |
| S4 | Enregistrements de terminal au plafond de sortie et de saisie |
| S5 | Refus d'autorisation et lectures d'API en rafale par un compte de A |

Seuils proposés, à arrêter avant l'essai par le responsable sécurité :

| Critère | Seuil proposé |
| --- | --- |
| Agent témoin | Jamais déconnecté ; une commande aboutit en moins de 10 s |
| Opérateur témoin | 95 % des lectures en moins de 2 s, aucune erreur 5xx |
| Processus | Aucun redémarrage ni arrêt pour mémoire ; `rmm-server` sous 1,5 Gio |
| Retour à la normale | CPU et mémoire à moins de 20 % au-dessus du repos en 5 min ; connexions revenues au repos |
| Disque | Croissance égale aux plafonds écrits, à 10 % près ; purge vérifiée |
