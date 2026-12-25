# Preuves et couverture des essais

| Métadonnée | Valeur |
| --- | --- |
| Référence | RMM-CSPN-COUV-001 |
| Révision / date | 0.1 — 25 décembre 2026 |
| État | Méthode et classement proposés ; **aucun candidat n'est inscrit, aucun essai n'est réussi sur un candidat** |
| Base de lecture | Version déclarée 0.17.24, commit `d56a69356e8f9eb19c5175de509dddfffdc25d7c` |
| Chantier | [DOS-06 / #78](https://github.com/pulsemyit/Palmi/issues/78) |

Ce document dit, pour chacun des 46 essais du [plan](08-plan-evaluation-et-recette.md), ce qui l'éprouve aujourd'hui et
ce qui manque. Le classement se modifie dans le [registre](20-couverture-des-essais.json) ; les tableaux du § 8 en sont
tirés par `node tools/cspn/dossier.mjs --write`.

## 1. Quatre faits à ne pas confondre

| Fait | Ce qui l'établit | Ce qu'il ne dit pas |
| --- | --- | --- |
| Le test est présent | Son nom exact existe dans son fichier, contrôlé à chaque CI | Qu'il passe |
| Il a déjà réussi | Une fiche de run, tous commits confondus | Qu'il passe sur le candidat |
| Il a réussi sur le candidat | Une fiche au commit du candidat, étape exécutée et non reprise du cache | Que le produit installé se comporte ainsi |
| Un tiers l'a jugé | Une fiche du CESTI | — |

Résultat d'un essai sur le candidat : **réussi**, **échoué**, **bloqué** (toujours avec le ticket en cause) ou **non
exécuté**. Un essai qui dépend d'un chantier ouvert est bloqué, même si ses tests actuels passent.

## 2. Quatre classes d'essais

| Classe | Sens |
| --- | --- |
| Test existant | Les tests cités couvrent le cas ; reste à les jouer sur le candidat |
| Test à compléter | Une partie du cas n'est éprouvée par aucun test. Ne peut pas être « réussi » |
| Recette système | Demande une pile, un poste ou un réseau réel ; les tests cités n'en couvrent que la logique |
| Essai du CESTI | Jugement indépendant, hors de portée de l'éditeur |

**Windows.** La CI compile le code Windows avec clippy, sans édition des liens et sans l'exécuter. Un test Rust cité
tourne donc sous Linux, même quand il porte sur le code Windows. Seule une recette `windows_x86_64`, avec la version exacte
du système et l'empreinte du binaire, vaut pour Windows.

## 3. Fiches de preuve

Une fiche JSON par run ou par recette, dans [`preuves/`](preuves/README.md). Elle cite et résume. Les journaux complets,
captures et relevés restent hors du dépôt, qui est public ; la fiche porte leur empreinte SHA-256.

| Fiche | Contenu | Écrite par |
| --- | --- | --- |
| Run Sève (`seve_run`) | Run, commit, commandes, plateforme, empreinte de chaque journal, résultat de chaque test cité, origine de chaque reprise du cache | `node tools/cspn/preuves.mjs collecter <run> --originaux <dossier>` |
| Recette (`recipe`) | Champs du § 4 du plan : système exact, configuration, exécutant (éditeur, tiers ou CESTI), attendu, observé, verdict, artefacts et originaux avec leur empreinte | À la main, contrôlée à chaque CI |

- **Expurger.** Secrets, jetons, courriels, noms de clients et de machines internes ne vont pas dans une fiche. Le contrôle
  refuse les formes courantes ; il ne remplace pas la relecture. L'exécutant se désigne par sa fonction.
- **Relire les originaux.** `node tools/cspn/preuves.mjs verifier --originaux <dossier>` recalcule leurs empreintes.
- **Lieu de conservation : à décider.** Les journaux restent lisibles par `seve logs <job>` ; leur durée de conservation
  par Sève n'est pas établie ici. Une copie durable, à accès restreint, est nécessaire avant le gel.
- **Détail exploitable d'un défaut non corrigé** : canal privé de [SECURITY.md](../../../SECURITY.md), jamais une fiche.

## 4. Cache et contrôles qui dépendent du jour

**Reprise du cache.** Sève ne rejoue pas une étape dont les entrées n'ont pas changé. La fiche note alors `proven`, avec le
job, le run et le commit où l'étape a réellement tourné. C'est recevable comme historique, pas comme preuve du candidat.

**Preuve du candidat.** Rejouer sans cache un run du commit candidat, puis collecter sa fiche :

```sh
seve ci rerun <run> --no-cache
node tools/cspn/preuves.mjs collecter <run> --originaux <dossier hors du dépôt>
```

La gate d'une intégration lit ses workflows dans la branche cible, avant l'intégration : un contrôle ajouté par le commit
candidat n'y figure pas. La fiche cite le commit du workflow lu ; un test absent se collecte sur un autre run du même commit.

**État extérieur au dépôt.** Les audits RustSec et npm et l'analyse de secrets n'ont pas de cache : leur résultat dépend du
jour. Un succès ancien ne vaut rien au gel. La revue exige qu'ils aient été joués sur le candidat le jour du gel, heure de
Paris.

**Test instable.** Sève relance une fois une étape rouge. Un test qui échoue puis réussit est noté `unstable` et n'est pas
une preuve.

## 5. Preuve d'un correctif

Un correctif se prouve deux fois : son test échoue sur la révision affectée, puis réussit sur la révision corrigée. Les deux
fiches sont citées dans `regressions` du registre, et le contrôle vérifie les deux résultats. Quand l'échec ne peut pas être
montré sans risque ou sans détail exploitable, seule la réussite est publiée et l'autre moitié suit le canal privé.

## 6. Revue de gel

```sh
node tools/cspn/dossier.mjs --gel
```

La commande échoue, avec la liste des points à lever, tant que l'un de ces faits manque :

- un candidat est inscrit, avec ses artefacts ;
- chaque fonction revendiquée a au moins un cas accepté et un cas refusé, **exécutés et réussis sur le candidat** ;
- chaque essai de l'éditeur est réussi sur le candidat ; aucun n'est bloqué ni « à compléter » ;
- chaque recette exigée porte sur un artefact du candidat, sur la bonne plateforme, par le bon exécutant ;
- une exclusion de périmètre est **confirmée** ; proposée, elle ne dispense de rien ;
- les contrôles du § 4 qui dépendent du jour ont été joués le jour du gel.

Dès que `candidate.freeze_date` est inscrite dans le [manifeste](13-manifeste-evaluation.json), `--check` rejoue cette revue à
chaque CI. TEST-46 n'est pas exigé : la revue avec le laboratoire vient après le gel. Une revue verte ne décide pas du gel.

## 7. Étanchéité entre organisations (C3)

Le test C3 tourne à chaque CI, sans condition ni filtre de chemins ; rien n'y est assoupli. Complété ici :

- un contrôle relève dans le code toute fonction publique d'accès aux données qui reçoit une portée d'organisation, et exige
  que le test C3 l'appelle. Il exige l'appel, pas la qualité de ce qu'il éprouve : cela reste à la relecture ;
- une écriture de la couche d'accès aux données vérifie elle-même l'organisation, sans compter sur le contrôle déjà fait
  par son appelant (défense en profondeur, dernier cas de [#295](https://github.com/pulsemyit/Palmi/issues/295)) ;
- création d'un groupe de même nom et réglages complets des agents IA, dans les deux sens.

Voir aussi [#19](https://github.com/pulsemyit/Palmi/issues/19).

## 8. Couverture

<!-- couverture : début, écrit par node tools/cspn/dossier.mjs --write -->

### Synthèse

| Classe | Cas | Dont bloqués |
| --- | --- | --- |
| Test existant | 13 | 0 |
| Test à compléter | 13 | 12 |
| Recette système | 19 | 5 |
| Essai du CESTI | 1 | 0 |

| Résultat sur le candidat | Cas |
| --- | --- |
| Réussi | 0 |
| Échoué | 0 |
| Bloqué | 17 |
| Non exécuté | 29 |

### Les 46 cas

| Cas | Fonctions | Classe | Tests présents | Réussite historique | Candidat | Jugement indépendant | Reste à produire |
| --- | --- | --- | --- | --- | --- | --- | --- |
| TEST-01 | FS-09 | Recette système (Linux amd64, Windows x86_64) | 1 | Réussi (1 sur 1) | Non exécuté | Non exécuté | Installation par un tiers, depuis les seules fournitures du candidat, sur un serveur et un poste vierges (#79). |
| TEST-02 | FS-07 | Recette système (Linux amd64) | 3 | Réussi (3 sur 3) | Non exécuté | Non exécuté | Vérification du paquet candidat réel, signatures comprises, puis d'une copie altérée : les tests portent sur des pièces synthétiques. |
| TEST-03 | FS-05 | Test existant | 4 | Réussi (4 sur 4) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-04 | FS-03, FS-05 | Test existant | 2 | Réussi (2 sur 2) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-05 | FS-04 | Test existant | 7 | Réussi (7 sur 7) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-06 | FS-04 | Test existant | 3 | Réussi (3 sur 3) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-07 | FS-04, FS-09 | Recette système (Windows x86_64) | 3 | Réussi (3 sur 3) | Non exécuté | Non exécuté | Essai avec un compte standard sur Windows x86_64 réel : DACL et DPAPI effectives. Les tests cités lisent des descripteurs, sous Linux. |
| TEST-08 | FS-01, FS-09 | Test à compléter | 3 | Réussi (3 sur 3) | Bloqué par #68 | Non exécuté | Second facteur imposé à chaque compte et parcours de récupération du profil d'authentification (DS-05). |
| TEST-09 | FS-01, FS-02 | Test à compléter | 3 | Réussi (3 sur 3) | Bloqué par #68 | Non exécuté | Preuve récente du second facteur exigée par le profil d'authentification (DS-05). |
| TEST-10 | FS-02, FS-03 | Test existant | 8 | Réussi (8 sur 8) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-11 | FS-03 | Test existant | 10 | Réussi (10 sur 10) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-12 | FS-03, FS-08 | Test existant | 4 | Réussi (4 sur 4) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-13 | FS-02, FS-06 | Test à compléter | 4 | Réussi (4 sur 4) | Bloqué par #67 | Non exécuté | Délai de coupure mesuré de bout en bout après un retrait (REST, WebSocket, flux). |
| TEST-14 | FS-02, FS-05 | Test existant | 6 | Réussi (6 sur 6) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-15 | FS-09 | Recette système (Linux amd64) | 4 | Réussi (4 sur 4) | Non exécuté | Non exécuté | Essai depuis un réseau non autorisé, IPv4 et IPv6, sur la pile du candidat. `test-proxy.sh` tourne à la construction de Caddy, hors `seve test`. |
| TEST-16 | FS-04, FS-09 | Recette système (Linux amd64, Windows x86_64) | 2 | Réussi (2 sur 2) | Non exécuté | Non exécuté | Relevé des ports du serveur, puis des ports et des tubes nommés de l'agent sur Windows x86_64 réel. |
| TEST-17 | FS-06, FS-08 | Recette système (Windows x86_64) | 5 | Réussi (5 sur 5) | Non exécuté | Non exécuté | Trois modes, refus et silence devant un utilisateur connecté, sur Windows x86_64 réel. |
| TEST-18 | FS-02, FS-06 | Test à compléter | 4 | Réussi (4 sur 4) | Bloqué par #311 | Non exécuté | Fermeture du bureau et des fichiers à la coupure, sans test dédié ; sort des passages déjà en file, à décider. |
| TEST-19 | FS-06, FS-08, FS-11 | Recette système (Windows x86_64) | 6 | Réussi (6 sur 6) | Non exécuté | Non exécuté | Coupure, reprise et droits NTFS sur Windows x86_64 réel : les tests cités tournent sous Linux. |
| TEST-20 | FS-06 | Recette système (Windows x86_64) | 5 | Réussi (5 sur 5) | Non exécuté | Non exécuté | Annulation et délai dépassé avec des descendants, sur Windows x86_64 réel ; la recette de l'annulation (docs/recette/lot5-annulation-windows.md) est écrite, pas jouée. |
| TEST-21 | FS-07 | Test à compléter | 2 | Réussi (2 sur 2) | Bloqué par #63, #65 | Non exécuté | Contrôle de signature du binaire à terminer ; dans le profil visé, ordre de mise à jour refusé (DS-06). |
| TEST-22 | FS-07 | Recette système (Windows x86_64) | 5 | Réussi (5 sur 5) | Non exécuté | Non exécuté | Quatre échecs sous le gestionnaire de services de Windows x86_64 réel. À requalifier si la mise à jour automatique est coupée dans le profil (DS-06). |
| TEST-23 | FS-07 | Test à compléter | 2 | Réussi (2 sur 2) | Bloqué par #63, #65 | Non exécuté | Politique de version à écrire et à éprouver, ou fonction coupée dans le profil (DS-06). |
| TEST-24 | FS-02, FS-12 | Test existant | 3 | Réussi (3 sur 3) | Non exécuté | Non exécuté | Hors profil : D-01, option A : MCP, OAuth et actions IA hors du profil, non confirmé. |
| TEST-25 | FS-06, FS-12 | Recette système (Linux amd64) | 3 | Réussi (3 sur 3) | Bloqué par #68 | Non exécuté | Second facteur à la validation d'une action. Hors profil : D-01, option A : MCP, OAuth et actions IA hors du profil, non confirmé. |
| TEST-26 | FS-02, FS-09, FS-12 | Test à compléter | 3 | Réussi (3 sur 3) | Bloqué par #65 | Non exécuté | Profil `RMM_PROFILE=cspn` : aucune fonction exclue joignable, accès antérieurs invalidés, preuve sur l'artefact. |
| TEST-27 | FS-09 | Test à compléter | 5 | Réussi (5 sur 5) | Bloqué par #65 | Non exécuté | Retrait des routes et exemptions restantes, refus des agents autres que Windows x86_64, preuve sur l'artefact. |
| TEST-28 | FS-08 | Test à compléter | 5 | Réussi (5 sur 5) | Bloqué par #77 | Non exécuté | Exhaustivité et intégrité du journal : limites connues suivies par #77. |
| TEST-29 | FS-08, FS-11 | Test à compléter | 3 | Réussi (3 sur 3) | Bloqué par #77 | Non exécuté | Comportement et alerte quand le journal ou son export échoue : à décider, puis à éprouver. |
| TEST-30 | FS-08 | Test à compléter | 4 | Réussi (4 sur 4) | Non exécuté | Non exécuté | Aucun test ne joue le passage planifié : seules les suppressions elles-mêmes sont éprouvées. |
| TEST-31 | FS-08, FS-11 | Test à compléter | 4 | Réussi (4 sur 4) | Bloqué par #73, #283 | Non exécuté | Borne de taille complète d'un enregistrement. |
| TEST-32 | FS-11 | Recette système (Linux amd64) | 4 | Réussi (4 sur 4) | Bloqué par #73, #284 | Non exécuté | Protocole de saturation (08, § 7.6) non joué. |
| TEST-33 | FS-06, FS-11 | Test à compléter | 5 | Réussi (5 sur 5) | Bloqué par #73 | Non exécuté | Campagne longue (`fuzz.yml`) jamais lancée : seule la version courte tourne à chaque CI. |
| TEST-34 | FS-01, FS-02, FS-09 | Recette système (Linux amd64) | 5 | Réussi (5 sur 5) | Bloqué par #69 | Non exécuté | Exercice du runbook de révocation sur une pile réelle : non joué. |
| TEST-35 | FS-09 | Recette système (Linux amd64) | 2 | Réussi (2 sur 2) | Non exécuté | Non exécuté | Balayage des images et des contextes de construction du candidat, avec secrets témoins. À rejouer le jour du gel : Analyse de secrets (gitleaks). |
| TEST-36 | FS-07, FS-09 | Recette système (Linux amd64) | 3 | Réussi (3 sur 3) | Bloqué par #12 | Non exécuté | Essai réel de construction depuis une source non approuvée ; réglages de Sève à attester par son exploitant (10, § 9). |
| TEST-37 | FS-07, FS-09, FS-11 | Test existant | 3 | Réussi (3 sur 3) | Non exécuté | Non exécuté | À rejouer le jour du gel : Audit des dépendances Rust (RustSec) ; Audit des dépendances npm (production, high). |
| TEST-38 | FS-10 | Test existant | 6 | Réussi (6 sur 6) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-39 | FS-10 | Test existant | 6 | Réussi (6 sur 6) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-40 | FS-09, FS-10 | Recette système (Linux amd64) | 3 | Réussi (3 sur 3) | Non exécuté | Non exécuté | Restauration du candidat sur une seconde pile vierge, avec des agents Windows qui reviennent, par un tiers (#79). |
| TEST-41 | FS-04, FS-05, FS-09, FS-10 | Recette système (Linux amd64, Windows x86_64) | 4 | Réussi (4 sur 4) | Bloqué par #69, #70 | Non exécuté | Exercices de perte et de compromission des clés, avec la transition d'identité du serveur, en cours de développement. |
| TEST-42 | FS-06, FS-08 | Test existant | 2 | Réussi (2 sur 2) | Non exécuté | Non exécuté | Exécution sur le candidat. |
| TEST-43 | FS-08, FS-09 | Recette système (Linux amd64, Windows x86_64) | 4 | Réussi (4 sur 4) | Non exécuté | Non exécuté | Relecture des journaux réels du serveur, du proxy et de l'agent Windows, jetons compris. |
| TEST-44 | FS-04, FS-06, FS-09, FS-11 | Recette système (Windows x86_64) | 1 | Réussi (1 sur 1) | Non exécuté | Non exécuté | Campagne complète de l'agent signé sur Windows x86_64 réel, seul système admis dans le profil (DS-04). |
| TEST-45 | FS-09 | Recette système (Linux amd64) | Aucun | — | Non exécuté | Non exécuté | Parcours complet par un relecteur extérieur, avec les seuls guides (#79). |
| TEST-46 | Toutes | Essai du CESTI | Aucun | — | Non exécuté | Non exécuté | Revue du paquet final avec le laboratoire, après le gel. Aucun CESTI n'est choisi. |

### Fonctions revendiquées

| Fonction | Revendiquée | Cas acceptés | Cas refusés | Réussite historique |
| --- | --- | --- | --- | --- |
| FS-01 | Oui | 1 | 4 | Réussi (5 sur 5) |
| FS-02 | Oui | 2 | 8 | Réussi (10 sur 10) |
| FS-03 | Oui | 2 | 4 | Réussi (6 sur 6) |
| FS-04 | Oui | 1 | 5 | Réussi (6 sur 6) |
| FS-05 | Oui | 2 | 3 | Réussi (5 sur 5) |
| FS-06 | Oui | 3 | 5 | Réussi (8 sur 8) |
| FS-07 | Oui | 1 | 4 | Réussi (5 sur 5) |
| FS-08 | Oui | 2 | 3 | Réussi (5 sur 5) |
| FS-09 | Oui | 2 | 5 | Réussi (7 sur 7) |
| FS-10 | Oui | 2 | 6 | Réussi (8 sur 8) |
| FS-11 | Oui | 1 | 6 | Réussi (7 sur 7) |
| FS-12 | Non. Accès automatisé (MCP, OAuth, actions IA) hors du profil visé (D-01, option A). L'exclusion se prouve par TEST-26. | 0 | 0 | — |

### Tests cités

Un test de la console est prouvé par son fichier entier : le journal ne nomme pas chaque test.

| Cas | Fichier : tests |
| --- | --- |
| TEST-01 | `deploy/tests/run.sh` : « installation : .env 0600, amorcage/ 0700, images au tag, adresses lues dans la configuration, aucun secret affiché » |
| TEST-02 | `tools/release/paquet-livraison.test.mjs` : « paquet assemblé : tout changement est vu », « signatures : paquet modifié refusé avant tout outil ; nom forgé jamais passé à tar comme option »<br>`tools/release/verifier-dist.test.mjs` : « binaire remplacé après le manifeste : refusé, même de taille égale » |
| TEST-03 | `crates/server-gateway/tests/handshake.rs` : `enrolement_puis_reconnexion_sans_jeton_et_audit_avec_ip_source`, `s5_jeton_expire_revoque_epuise_ou_inconnu_refuse`<br>`crates/server-core/tests/db_parc.rs` : `s5_jeton_expire_revoque_ou_epuise_refuse`<br>`crates/agent/tests/connection.rs` : `enrolement_complet_puis_jeton_efface` |
| TEST-04 | `crates/server-core/tests/db_parc.rs` : `la_consommation_d_un_jeton_est_atomique`, `des_enrolements_concurrents_restent_dans_l_organisation_de_leur_jeton` |
| TEST-05 | `crates/agent/tests/connection.rs` : `un_certificat_different_de_l_epingle_est_refuse_sans_rien_envoyer`, `une_autre_cle_serveur_que_celle_enregistree_est_refusee`, `une_signature_serveur_invalide_est_refusee_a_l_enrolement`, `une_version_de_protocole_inconnue_du_serveur_est_refusee_avant_le_jeton`<br>`crates/protocol/src/handshake.rs` : `une_interception_tls_fait_echouer_la_signature`, `une_signature_d_agent_ne_vaut_pas_signature_de_serveur`<br>`crates/server-gateway/tests/handshake.rs` : `signature_invalide_interception_et_chemin_inconnu_refuses` |
| TEST-06 | `crates/server-gateway/tests/handshake.rs` : `une_authentification_d_agent_rejouee_est_refusee`<br>`crates/agent/tests/connection.rs` : `une_signature_serveur_rejouee_est_refusee`<br>`crates/protocol/src/handshake.rs` : `une_signature_rejouee_sur_une_autre_connexion_est_refusee` |
| TEST-07 | `crates/agent-windows/src/sddl.rs` : `le_repertoire_prive_coupe_l_heritage_et_ne_garde_que_system_et_les_administrateurs`, `le_repertoire_d_installation_n_ouvre_aux_utilisateurs_que_lecture_et_execution`, `un_repertoire_prepare_par_un_utilisateur_est_refuse_avec_la_marche_a_suivre` |
| TEST-08 | `apps/console/tests/integration/auth.spec.ts` : « activation TOTP puis connexion en deux étapes »<br>`apps/console/tests/integration/member-admin.spec.ts` : « 2FA exigée : bloqué jusqu'à l'enrôlement, qui reste ouvert ; ensuite plus de désactivation », « réinitialiser la 2FA : facteur effacé, sessions fermées, nouvel enrôlement exigé » |
| TEST-09 | `apps/console/tests/integration/member-admin.spec.ts` : « connexion de plus de 15 minutes : actions sensibles et retrait refusés, les autres permises », « connexion de plus de 15 minutes : changement de rôle et invitation d’un administrateur ou d’un propriétaire refusés, sans effet »<br>`crates/server-api/tests/ai_actions.rs` : `ni_un_autre_membre_ni_une_connexion_ancienne_ne_valident` |
| TEST-10 | `crates/server-api/tests/roles.rs` : `chaque_route_respecte_la_matrice_role_capacite`, `la_table_des_droits_couvre_exactement_le_contrat`, `les_routes_de_l_instance_sont_reservees_a_son_administrateur`<br>`crates/server-api/tests/fonctionnalites.rs` : `une_fonctionnalite_coupee_est_refusee_a_tous_les_roles_et_rallumable`<br>`crates/server-api/tests/acces.rs` : `une_requete_sans_organisation_active_ou_a_role_inconnu_est_refusee`<br>`apps/console/tests/integration/matrice-roles.spec.ts` : « nommer, rétrograder, retirer un propriétaire : au seul propriétaire », « administration de l’instance : refusée à tout rôle d’organisation, propriétaire compris »<br>`apps/console/tests/integration/auth.spec.ts` : « un administrateur ne nomme pas de propriétaire » |
| TEST-11 | `crates/server-core/tests/c3_etancheite.rs` : `c3_l_organisation_a_ne_voit_ni_ne_modifie_aucune_ressource_de_b`, `c3_meta_toute_table_avec_organization_id_est_couverte_par_le_test`, `c3_meta_toute_fonction_a_portee_d_organisation_est_appelee_par_le_test`<br>`crates/server-api/tests/c3_http.rs` : `c3_http_l_organisation_a_n_atteint_aucune_ressource_de_b`, `c3_http_le_flux_sse_de_a_ne_recoit_rien_de_b`<br>`apps/console/tests/integration/c3-console.spec.ts` : « chaque route de server/api/** est éprouvée, ou déclarée sans ressource d'organisation », « chaque endpoint de Better Auth est éprouvé, ou déclaré sans ressource d'organisation », « B est intact après toutes les tentatives de A »<br>`crates/server-relay/src/tests.rs` : `un_spectateur_d_une_autre_organisation_ne_voit_pas_la_session`, `une_organisation_ne_peut_pas_epuiser_le_relais_des_autres` |
| TEST-12 | `crates/server-core/tests/c3_etancheite.rs` : `c3_une_machine_transferee_ne_recoit_plus_rien_de_son_ancienne_organisation`<br>`crates/server/tests/transfert_machine.rs` : `c4_la_cli_transfere_une_machine_desactivee_et_l_audite_des_deux_cotes`, `c4_le_transfert_refuse_une_machine_ou_un_groupe_d_une_autre_organisation`<br>`crates/server-core/tests/db_parc.rs` : `c4_changement_d_organisation_explicite_et_audite_des_deux_cotes` |
| TEST-13 | `crates/server-relay/src/tests.rs` : `sans_jeton_neuf_a_l_echeance_la_jambe_du_navigateur_est_fermee`, `un_jeton_neuf_refuse_ferme_la_jambe_aussitot`<br>`apps/console/tests/integration/member-admin.spec.ts` : « compte d'une seule organisation : connexion refusée, sessions et accès coupés, personne prévenue, audit »<br>`apps/console/tests/integration/mcp-oauth.spec.ts` : « liste, révocation (rafraîchissement refusé, écran de nouveau exigé), 404 ensuite ; audit » |
| TEST-14 | `crates/server-api/tests/machine_desactivee.rs` : `desactiver_une_machine_coupe_sa_session_et_refuse_ses_ordres`, `une_machine_retiree_sort_du_parc_et_garde_son_historique_lisible`<br>`crates/server/tests/terminal_e2e.rs` : `desactiver_ou_retirer_une_machine_ferme_ses_sessions_du_relais`<br>`crates/server-gateway/tests/handshake.rs` : `un_agent_desactive_est_refuse_et_le_refus_est_audite`<br>`crates/server-tasks/tests/deploiements.rs` : `une_machine_desactivee_ne_telecharge_plus_meme_avec_un_jeton_valable`<br>`crates/server-core/tests/db_mises_a_jour.rs` : `une_machine_desactivee_ne_telecharge_plus_le_binaire_de_l_agent` |
| TEST-15 | `crates/server-core/src/ip.rs` : `s14_un_xff_forge_pointant_une_ip_listee_est_rejete`, `une_ipv4_vue_en_ipv6_mappee_est_ramenee_en_ipv4`<br>`crates/server-api/tests/acces.rs` : `s14_une_ip_non_listee_avec_un_x_forwarded_for_forge_est_rejetee`<br>`apps/console/tests/unit/ip-filter.spec.ts` : « S14 : IP non listée + X-Forwarded-For forgé pointant une IP listée → rejet » |
| TEST-16 | `crates/server/tests/terminal_e2e.rs` : `l_ecouteur_agents_ne_sert_que_le_plan_agent`<br>`crates/server/src/config.rs` : `l_ecouteur_des_metriques_est_distinct_des_deux_plans` |
| TEST-17 | `crates/server-api/tests/desktop.rs` : `les_trois_modes_de_consentement_du_groupe_arrivent_a_l_agent`<br>`crates/agent-windows/src/desktop/consent.rs` : `les_trois_modes_du_groupe`, `refus_et_silence_refusent_la_session`<br>`crates/server-relay/src/tests.rs` : `un_refus_de_l_agent_ferme_la_session_aussitot`, `l_acceptation_d_un_consentement_redemande_est_journalisee` |
| TEST-18 | `crates/server-api/tests/fonctionnalites.rs` : `couper_une_fonctionnalite_laisse_arreter_ce_qui_tourne`, `couper_le_terminal_ferme_les_sessions_ouvertes_de_l_organisation`, `une_fonctionnalite_coupee_est_refusee_a_tous_les_roles_et_rallumable`<br>`crates/server-tasks/tests/taches_planifiees.rs` : `fonctionnalite_coupee_ou_passage_manque_saute_le_passage` |
| TEST-19 | `crates/server/tests/files_e2e.rs` : `envoi_et_recuperation_reprennent_apres_coupure_sans_fichier_partiel`, `la_fin_par_l_utilisateur_du_poste_est_definitive`<br>`crates/server-api/tests/fichiers.rs` : `lister_creer_supprimer_passent_par_l_agent_et_sont_audites`<br>`crates/agent/src/files/tests.rs` : `une_empreinte_fausse_supprime_le_temporaire_et_ne_laisse_rien`, `un_ecrasement_conserve_la_liste_d_acces`, `les_liens_ne_sont_ni_ecrits_ni_lus_a_travers` |
| TEST-20 | `crates/agent/tests/orders.rs` : `le_delai_depasse_termine_le_processus_et_ses_enfants`, `un_descendant_qui_change_de_session_est_termine_aussi`, `l_annulation_termine_l_execution`<br>`crates/agent-windows/src/exec/mod.rs` : `la_descendance_suit_les_parents_sans_boucler`<br>`crates/server-tasks/tests/deploiements.rs` : `annuler_un_deploiement_arrete_ses_installations_en_cours` |
| TEST-21 | `crates/agent/tests/update.rs` : `un_binaire_corrompu_est_refuse_et_l_ancien_reste_intact`<br>`crates/agent/src/update/tests.rs` : `les_ordres_irrecevables_sont_refuses_avant_tout_telechargement` |
| TEST-22 | `crates/agent/tests/update.rs` : `un_nouvel_agent_qui_plante_en_essai_declenche_le_retour_arriere`, `un_nouvel_agent_qui_boucle_remet_l_ancien_qui_le_rapporte`<br>`crates/agent/src/update/tests.rs` : `le_gardien_remet_l_ancien_binaire_quand_le_nouveau_ne_demarre_jamais`, `une_coupure_de_courant_a_chaque_etape_reste_recuperable`<br>`crates/agent-windows/src/update/mod.rs` : `la_bascule_arme_le_gardien_sur_l_ancien_binaire_avant_de_changer_le_service` |
| TEST-23 | `crates/agent/src/update/tests.rs` : `une_version_est_un_identifiant_sur`<br>`crates/server-core/tests/db_mises_a_jour.rs` : `une_version_retiree_n_est_plus_servie_meme_avec_un_jeton_valable` |
| TEST-24 | `crates/server-api/tests/mcp.rs` : `une_demande_d_action_est_liee_au_client_oauth_qui_l_a_proposee`<br>`crates/server-api/tests/ai_desktop.rs` : `une_session_validee_n_est_pilotee_que_par_le_client_oauth_qui_l_a_proposee`<br>`crates/server-core/tests/db_ai_actions.rs` : `une_demande_n_est_visible_que_du_client_oauth_qui_l_a_proposee` |
| TEST-25 | `crates/server-api/tests/ai_desktop.rs` : `pendant_la_session_toute_ecriture_de_la_console_hors_liste_permise_est_refusee`, `tant_qu_un_agent_ia_tient_un_poste_la_console_de_la_personne_n_agit_pas`<br>`crates/server-api/tests/mcp.rs` : `l_agent_propose_et_seule_la_personne_valide_dans_la_console` |
| TEST-26 | `apps/console/tests/integration/console-securite.spec.ts` : « inscription anonyme, autorisation, jeton et découverte répondent 404 ; aucun client créé », « documents de découverte servis par Nitro à la racine : 404 »<br>`crates/server/src/config.rs` : `sans_ressource_le_serveur_mcp_n_est_pas_monte` |
| TEST-27 | `apps/console/tests/integration/billing.spec.ts` : « aucune route de facturation, le reste fonctionne »<br>`apps/console/tests/unit/feedback.spec.ts` : « sans aucune variable : désactivé, rien à charger »<br>`apps/console/tests/unit/lead.spec.ts` : « sans configuration : 503 sans appel »<br>`apps/console/tests/unit/signup.spec.ts` : « fermée par défaut, en auto-hébergé comme en hébergé, même avec les autres réglages posés »<br>`crates/server-api/tests/usage_facturable.rs` : `en_auto_hebergement_la_route_n_existe_pas` |
| TEST-28 | `crates/server-api/tests/parc.rs` : `chaque_action_sensible_est_auditee_avec_acteur_cible_et_ip`<br>`crates/server-api/tests/roles.rs` : `les_refus_en_rafale_sont_audites_dans_une_limite`<br>`apps/console/tests/integration/impersonation.spec.ts` : « chaque route d’écriture de la console est refusée et auditée, les sept actions sur un membre comprises »<br>`apps/console/tests/integration/auth.spec.ts` : « l'action faite sous l'identité d'un autre est auditée avec l'administrateur réel (impersonatedBy) »<br>`apps/console/tests/integration/console-securite.spec.ts` : « chaque chemin modifiant (POST) de Better Auth est audité, ou déclaré sans audit avec sa raison » |
| TEST-29 | `apps/console/tests/integration/console-securite.spec.ts` : « action d’administration de l’instance dont l’audit échoue : erreur AUDIT_WRITE_FAILED ; ailleurs, au mieux »<br>`crates/server-relay/src/tests.rs` : `base_en_echec_la_session_continue_et_l_enregistrement_est_tronque`, `file_saturee_la_session_n_attend_pas_et_l_enregistrement_est_tronque` |
| TEST-30 | `crates/server-core/src/db_tests.rs` : `la_purge_respecte_la_retention`<br>`crates/server-core/tests/db_terminal_recordings.rs` : `la_purge_supprime_les_enregistrements_hors_retention_et_leurs_lots`<br>`crates/server-core/tests/db_robustesse.rs` : `e3_l_historique_d_execution_est_purge_a_la_retention`<br>`crates/server-core/tests/db_fin_de_contrat.rs` : `les_donnees_sont_supprimees_a_l_echeance_et_pas_avant` |
| TEST-31 | `crates/server-api/tests/terminal_recordings.rs` : `une_session_est_enregistree_et_relue_par_l_admin_chaque_lecture_auditee`, `la_relecture_sert_chaque_lot_dans_l_ordre`<br>`crates/server-relay/src/tests.rs` : `au_dela_du_plafond_la_sortie_n_est_plus_enregistree_mais_les_saisies_si`, `au_plafond_des_saisies_la_session_est_fermee_et_rien_ne_passe_sans_trace` |
| TEST-32 | `crates/server-gateway/tests/bornes_session.rs` : `un_agent_trop_bavard_est_ralenti`, `l_inventaire_est_borne_et_espace`<br>`crates/server-gateway/tests/load.rs` : `p1_p6_cent_agents_connectes_puis_reconnexion_de_masse`<br>`crates/server-gateway/tests/admission.rs` : `le_plafond_des_connexions_en_cours_d_admission_est_tenu_puis_libere` |
| TEST-33 | `crates/protocol/tests/entrees_hostiles.rs` : `la_poignee_de_main_supporte_les_mutations`, `les_messages_de_controle_supportent_les_mutations`, `une_trame_de_controle_trop_grande_est_refusee_sans_allocation`<br>`crates/desktop/tests/tube_hostile.rs` : `le_tube_supporte_les_mutations`<br>`crates/server-relay/tests/images_hostiles.rs` : `les_images_supportent_les_mutations` |
| TEST-34 | `crates/server-auth/src/verifier.rs` : `cle_retiree_puis_panne_repetee_refusee_a_la_borne`, `rotation_recouvrement_retrait_puis_redemarrage`, `invalidation_refuse_aussitot_la_cle_revoquee`<br>`crates/server/tests/observabilite.rs` : `sighup_revoque_a_chaud_les_cles_de_jetons`<br>`apps/console/tests/integration/jwks-rotation.spec.ts` : « révocation d'urgence : la clé supprimée n'est plus publiée et une autre signe » |
| TEST-35 | `apps/console/tests/unit/compose-hardening.spec.ts` : « le contexte de Caddy exclut .env, ses copies, l’amorçage et les sauvegardes »<br>`apps/console/tests/unit/compose-cspn.spec.ts` : « n’embarque aucun secret et laisse vides les options hors profil » |
| TEST-36 | `tools/secrets-signature.test.mjs` : « aucun workflow ne remet une clé de signature hors du tag et de la demande »<br>`tools/origine-livraison.test.mjs` : « agents : fichiers extraits contrôlés contre le manifeste avant tout artefact et toute release »<br>`tools/entrees-figees.test.mjs` : « outils téléchargés par les scripts : version et SHA-256 figés, téléchargement vérifié » |
| TEST-37 | `tools/exceptions.test.mjs` : « audit : l'échéance du jour même est encore valable, celle de la veille non », « audit : sans date, date dépassée ou trop lointaine, refusée »<br>`tools/trivy-bloquant.test.mjs` : « main.yml : chaque publication au registre est précédée de Trivy bloquant sur CRITICAL » |
| TEST-38 | `deploy/backup/tests/run.sh` : « sauvegarde complète », « manifeste : empreintes du certificat et de la clé, images, quatre fichiers, paquets », « aucun secret en clair dans la sauvegarde ni dans la sortie », « signature valide acceptée », « matériel chiffré pour une autre clé : refusé », « format 1 : vérifiable avec les deux clés » |
| TEST-39 | `deploy/backup/tests/run.sh` : « octet altéré : empreinte refusée », « manifeste altéré : signature refusée », « manifeste re-signé par l'attaquant : refusé », « restauration d'une sauvegarde forgée : refusée », « sauvegarde de plus de 30 jours : refusée par défaut », « --sans-signature : arrêt après l'affichage des images » |
| TEST-40 | `deploy/backup/tests/run.sh` : « ordre : create, matériel, base, démarrage, contrôle de l'empreinte », « restauration complète sur pile vierge »<br>`crates/server-gateway/tests/renouvellement_identites.rs` : `le_materiel_sauvegarde_ramene_le_parc_apres_un_demarrage_a_vide` |
| TEST-41 | `crates/agent/tests/renouvellement_identites.rs` : `une_nouvelle_cle_serveur_exige_l_effacement_de_l_ancienne_sur_le_poste`, `un_agent_absent_pendant_le_renouvellement_reste_bloque_a_son_retour`<br>`crates/server-gateway/tests/renouvellement_identites.rs` : `un_poste_remis_en_confiance_garde_sa_machine_et_refuse_l_ancien_materiel`<br>`crates/recovery/tests/ceremonie.rs` : `les_demandes_piegees_sont_refusees_sans_rien_ecrire` |
| TEST-42 | `crates/server-core/tests/db_robustesse.rs` : `s8_les_arguments_d_une_version_corrigee_puis_relancee_sont_audites`<br>`crates/server-tasks/tests/deploiements.rs` : `apres_relancer_un_ancien_resultat_ne_clot_pas_la_nouvelle_tentative` |
| TEST-43 | `crates/server/tests/observabilite.rs` : `aucun_secret_dans_les_journaux`<br>`crates/server-api/tests/executions.rs` : `les_parametres_d_un_script_partent_en_variables_et_les_secrets_ne_sont_jamais_conserves`<br>`apps/console/tests/unit/ip-filter.spec.ts` : « journal des refus : ni chaîne de requête, ni jeton de réinitialisation, ni identifiant d’invitation »<br>`crates/server-core/src/db_tests.rs` : `s11_le_jeton_est_stocke_hache` |
| TEST-44 | `crates/agent-windows/src/install/mod.rs` : `le_jeton_en_argument_est_refuse` |

| Fonction | Cas acceptés | Cas refusés |
| --- | --- | --- |
| FS-01 | `apps/console/tests/integration/auth.spec.ts` : « activation TOTP puis connexion en deux étapes » | `apps/console/tests/integration/auth.spec.ts` : « mauvais mot de passe : refus et entrée d'audit en échec », « pas d'inscription libre »<br>`apps/console/tests/integration/auth-hardening.spec.ts` : « connexion : la 4e tentative en 10 s depuis une même adresse reçoit 429, une autre adresse non »<br>`apps/console/tests/integration/member-admin.spec.ts` : « 2FA exigée : bloqué jusqu'à l'enrôlement, qui reste ouvert ; ensuite plus de désactivation » |
| FS-02 | `crates/server-auth/src/verifier.rs` : `jeton_valide`<br>`crates/server-api/tests/roles.rs` : `chaque_route_respecte_la_matrice_role_capacite` | `crates/server-auth/src/verifier.rs` : `signature_d_une_autre_cle_refusee`, `jeton_expire_refuse`, `mauvaise_audience_refusee`, `alg_none_refuse`<br>`crates/server-api/tests/roles.rs` : `les_routes_de_l_instance_sont_reservees_a_son_administrateur`<br>`crates/server-api/tests/acces.rs` : `sans_jeton_valide_tout_est_refuse_en_401`<br>`crates/server-relay/src/tests.rs` : `sans_jeton_neuf_a_l_echeance_la_jambe_du_navigateur_est_fermee`, `un_jeton_neuf_refuse_ferme_la_jambe_aussitot` |
| FS-03 | `crates/server-core/tests/c3_etancheite.rs` : `c3_une_machine_retiree_de_b_et_reenrolee_dans_a_laisse_son_historique_a_b`<br>`crates/server/tests/transfert_machine.rs` : `c4_la_cli_transfere_une_machine_desactivee_et_l_audite_des_deux_cotes` | `crates/server-core/tests/c3_etancheite.rs` : `c3_l_organisation_a_ne_voit_ni_ne_modifie_aucune_ressource_de_b`, `c3_une_machine_transferee_ne_recoit_plus_rien_de_son_ancienne_organisation`<br>`crates/server-api/tests/c3_http.rs` : `c3_http_l_organisation_a_n_atteint_aucune_ressource_de_b`<br>`crates/server/tests/transfert_machine.rs` : `c4_le_transfert_refuse_une_machine_ou_un_groupe_d_une_autre_organisation` |
| FS-04 | `crates/protocol/src/handshake.rs` : `une_poignee_de_main_complete_se_verifie_des_deux_cotes` | `crates/agent/tests/connection.rs` : `un_certificat_different_de_l_epingle_est_refuse_sans_rien_envoyer`, `une_autre_cle_serveur_que_celle_enregistree_est_refusee`, `une_signature_serveur_invalide_est_refusee_a_l_enrolement`<br>`crates/server-gateway/tests/handshake.rs` : `signature_invalide_interception_et_chemin_inconnu_refuses`, `une_authentification_d_agent_rejouee_est_refusee` |
| FS-05 | `crates/server-gateway/tests/handshake.rs` : `enrolement_puis_reconnexion_sans_jeton_et_audit_avec_ip_source`<br>`crates/agent/tests/connection.rs` : `enrolement_complet_puis_jeton_efface` | `crates/server-gateway/tests/handshake.rs` : `s5_jeton_expire_revoque_epuise_ou_inconnu_refuse`<br>`crates/server-core/tests/db_parc.rs` : `s5_jeton_expire_revoque_ou_epuise_refuse`, `la_consommation_d_un_jeton_est_atomique` |
| FS-06 | `crates/server-relay/src/tests.rs` : `une_session_relaie_dans_les_deux_sens_puis_se_termine_proprement`<br>`crates/server-api/tests/desktop.rs` : `les_trois_modes_de_consentement_du_groupe_arrivent_a_l_agent`<br>`crates/agent-windows/src/desktop/consent.rs` : `les_trois_modes_du_groupe` | `crates/server-relay/src/tests.rs` : `un_jeton_rejoue_ou_d_une_autre_session_est_refuse`, `un_spectateur_d_une_autre_organisation_ne_voit_pas_la_session`, `un_refus_de_l_agent_ferme_la_session_aussitot`<br>`crates/agent-windows/src/desktop/consent.rs` : `refus_et_silence_refusent_la_session`<br>`crates/agent-windows/src/desktop/pipe.rs` : `le_nom_du_tube_est_propre_a_la_session_et_verifie` |
| FS-07 | `crates/agent/tests/update.rs` : `un_nouvel_agent_qui_se_connecte_en_essai_est_bascule` | `crates/agent/tests/update.rs` : `un_binaire_corrompu_est_refuse_et_l_ancien_reste_intact`, `un_nouvel_agent_qui_plante_en_essai_declenche_le_retour_arriere`<br>`crates/agent/src/update/tests.rs` : `les_ordres_irrecevables_sont_refuses_avant_tout_telechargement`, `le_gardien_remet_l_ancien_binaire_quand_le_nouveau_ne_demarre_jamais` |
| FS-08 | `crates/server-core/tests/db_parc.rs` : `s8_l_audit_est_ecrit_dans_la_transaction_de_l_action`<br>`crates/server-api/tests/parc.rs` : `chaque_action_sensible_est_auditee_avec_acteur_cible_et_ip` | `crates/server-core/src/db_tests.rs` : `le_journal_d_audit_ne_se_modifie_pas`<br>`crates/server-api/tests/journaux.rs` : `le_journal_security_exige_son_droit_et_sa_lecture_est_auditee`<br>`apps/console/tests/integration/console-securite.spec.ts` : « action d’administration de l’instance dont l’audit échoue : erreur AUDIT_WRITE_FAILED ; ailleurs, au mieux » |
| FS-09 | `crates/server-core/src/ip.rs` : `une_ip_listee_passe_une_autre_est_refusee`<br>`crates/server-core/tests/db_parc.rs` : `s14_liste_d_ip_par_organisation` | `crates/server-core/src/ip.rs` : `s14_un_xff_forge_pointant_une_ip_listee_est_rejete`, `un_client_direct_qui_forge_x_forwarded_for_est_ignore`<br>`crates/server-api/tests/acces.rs` : `s14_une_ip_non_listee_avec_un_x_forwarded_for_forge_est_rejetee`<br>`crates/agent-windows/src/sddl.rs` : `un_repertoire_prepare_par_un_utilisateur_est_refuse_avec_la_marche_a_suivre`<br>`crates/server-gateway/tests/proxy_protocol.rs` : `proxy_de_confiance_sans_en_tete_connexion_refusee` |
| FS-10 | `deploy/backup/tests/run.sh` : « signature valide acceptée », « restauration complète sur pile vierge » | `deploy/backup/tests/run.sh` : « manifeste altéré : signature refusée », « manifeste re-signé par l'attaquant : refusé », « signature d'une autre clé que celle de confiance : refusée », « octet altéré : empreinte refusée », « signature absente : restauration refusée », « sauvegarde de plus de 30 jours : refusée par défaut » |
| FS-11 | `crates/protocol/src/codec.rs` : `un_message_fait_l_aller_retour_dans_son_enveloppe` | `crates/protocol/src/codec.rs` : `une_trame_trop_grande_est_refusee_avant_analyse`, `une_trame_illisible_est_une_erreur`<br>`crates/server-relay/src/leg.rs` : `une_trame_plus_grande_que_la_limite_est_refusee`<br>`crates/server/src/operator.rs` : `une_connexion_lente_sur_les_en_tetes_est_coupee`<br>`crates/server-gateway/tests/admission.rs` : `une_trame_d_un_mebioctet_avant_l_authentification_est_refusee`<br>`crates/server-gateway/tests/bornes_session.rs` : `des_trames_illisibles_en_rafale_coupent_la_session` |

### Recettes antérieures

Jouées avant ce registre, sans fiche : aucune ne vaut pour un candidat.

| Cas | Recette | Portée |
| --- | --- | --- |
| TEST-01 | [installation-profil-cspn.md](../../recette/installation-profil-cspn.md) | 0.17.20, par l'éditeur, serveur seul, sans domaine public |
| TEST-01 | [installation-restauration-vm-linux.md](../../recette/installation-restauration-vm-linux.md) | commit dae3b3a, par l'éditeur, arm64 |
| TEST-01 | [installation-reprise-banc-local.md](../../recette/installation-reprise-banc-local.md) | 0.17.24, par l'éditeur, depuis un paquet d'essai, agents Linux, sans domaine public |
| TEST-07 | [securite-e6.md](../../recette/securite-e6.md) | commit 9798be2, Windows 11 ARM64, installation seulement |
| TEST-15 | [installation-profil-cspn.md](../../recette/installation-profil-cspn.md) | 0.17.20, par l'éditeur, deux réseaux simulés, IPv4 et IPv6 |
| TEST-16 | [installation-profil-cspn.md](../../recette/installation-profil-cspn.md) | 0.17.20, par l'éditeur, ports du serveur seulement |
| TEST-17 | [lot4-bureau-distant.md](../../recette/lot4-bureau-distant.md) | Windows 11 ARM64 |
| TEST-17 | [lot-x86_64-windows.md](../../recette/lot-x86_64-windows.md) | commit 8c468c6, Windows 11 x86_64 |
| TEST-19 | [lot-x86_64-windows.md](../../recette/lot-x86_64-windows.md) | commit 8c468c6, Windows 11 x86_64 |
| TEST-22 | [retour-arriere-scm.md](../../recette/retour-arriere-scm.md) | Windows 11 ARM64, binaires aarch64 et x86_64 émulé |
| TEST-35 | [installation-profil-cspn.md](../../recette/installation-profil-cspn.md) | 0.17.20, par l'éditeur, quatre images |
| TEST-40 | [sauvegarde-b3.md](../../recette/sauvegarde-b3.md) | 27 novembre 2026, poste local, une machine |
| TEST-40 | [installation-restauration-vm-linux.md](../../recette/installation-restauration-vm-linux.md) | commit dae3b3a, par l'éditeur, arm64 |
| TEST-40 | [installation-reprise-banc-local.md](../../recette/installation-reprise-banc-local.md) | 0.17.24, par l'éditeur, second hôte virtuel vierge, agents Linux |
| TEST-41 | [installation-reprise-banc-local.md](../../recette/installation-reprise-banc-local.md) | 0.17.24, par l'éditeur, perte et nouvelle identité, agents Linux ; transition d'identité non livrée |
| TEST-43 | [installation-profil-cspn.md](../../recette/installation-profil-cspn.md) | 0.17.20, par l'éditeur, journaux du serveur seulement |
| TEST-44 | [lot-x86_64-windows.md](../../recette/lot-x86_64-windows.md) | commit 8c468c6, agent non signé |

### Fiches

| Fiche | Nature | Commit | Fin ou date | Contenu |
| --- | --- | --- | --- | --- |
| [r_9z4v0yzc01nu1ui9](preuves/r_9z4v0yzc01nu1ui9.json) | Run Sève | `1d700ea6` | 2026-12-25T18:59:29.084Z | 2 tests cités, dont 0 repris du cache et 2 en échec |
| [r_gapwr6coakhi7y0t](preuves/r_gapwr6coakhi7y0t.json) | Run Sève | `d56a6935` | 2026-12-25T17:41:30.996Z | 198 tests cités, dont 197 repris du cache |
| [r_qw0zs7pt9handobh](preuves/r_qw0zs7pt9handobh.json) | Run Sève | `5eac93f7` | 2026-12-25T19:32:54.496Z | 7 tests cités, dont 6 repris du cache |

### Correctifs prouvés avant et après

| Correctif | Tests | Échec sur | Réussite sur |
| --- | --- | --- | --- |
| Contrôle de l'organisation dans une écriture de la couche d'accès aux données | `crates/server-core/tests/c3_etancheite.rs` : `c3_l_organisation_a_ne_voit_ni_ne_modifie_aucune_ressource_de_b` | r_9z4v0yzc01nu1ui9 | r_qw0zs7pt9handobh |
| Toute fonction à portée d'organisation appelée par le test C3 | `crates/server-core/tests/c3_etancheite.rs` : `c3_meta_toute_fonction_a_portee_d_organisation_est_appelee_par_le_test` | r_9z4v0yzc01nu1ui9 | r_qw0zs7pt9handobh |

<!-- couverture : fin -->
