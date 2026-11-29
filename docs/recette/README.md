# Recettes réelles

Ce dossier consigne les vérifications faites **sur de vraies machines**, en complément des tests
automatisés de la CI (CDC §6.1, §6.2). On n'y écrit que ce qui a été réellement joué, avec la date, les
versions et ce qui reste à vérifier. Les clients utilisés sont dans [`tools/recette/`](../../tools/recette/README.md).

## Environnement

- **Poste** : VM **Windows 11 Pro ARM64**, build 26300, sous **QEMU avec HVF** sur un Mac M5 (4 vCPU,
  6 Go pour le lot 0).
- **Serveur** : pile `deploy/compose` en mode local (`docker-compose.local.yml`) sur le même Mac,
  console sur `console.rmm.localhost` avec le certificat interne de Caddy.
- **Agent** : `rmm-agent.exe` **aarch64**, non signé (lot 8 reporté).
- **Serveur Linux** (recette d'installation et de restauration) : VM **Debian 12 arm64** vierge
  (QEMU HVF, même Mac), pile de production `docker-compose.yml` avec `RMM_DOMAIN=rmm.localhost`, agent
  Linux `.deb` arm64 sur la VM elle-même.

> **Une VM ARM ne valide pas x86_64.** Tout ce qui est marqué « vérifié sur VM » l'est pour
> `aarch64-pc-windows-msvc`. La cible n°1 reste `x86_64-pc-windows-msvc` : chaque recette est à rejouer
> sur une machine x86_64 réelle, qui est **exigée** pour les mesures du lot 4 (latence, charge).

## État par lot

Légende : **vérifié sur VM** (critères joués sur la VM ARM64, éventuellement en partie) ; **vérifié en local** (pile
sur le poste, parc = la VM) ; **testé en CI
seulement** (tests automatisés, aucune recette réelle consignée) ; **non vérifié** (ni l'un ni l'autre,
ou pas encore construit).

| Lot | État | Vérifié sur la VM | Reste à vérifier | Recette |
|---|---|---|---|---|
| 0 — Preuve de concept | **vérifié sur VM** | critères 1 à 8 | x86_64 | [lot0-vm-windows-arm64.md](lot0-vm-windows-arm64.md) |
| 1 — Socle serveur et console | testé en CI seulement | API de la console utilisée par toutes les recettes | écrans de la console avec des données réelles | — |
| 2 — Commandes et terminal | **vérifié sur VM** (en partie) | exécution PowerShell en `SYSTEM` (critère 3 compris : processus enfant tué) ; terminal ConPTY en `SYSTEM` (critère 2) | contexte `LoggedOnUser` ; critère 1 sur 10 machines ; x86_64 | [lot0](lot0-vm-windows-arm64.md#vérifications-complémentaires), [terminal-vm-windows-arm64.md](terminal-vm-windows-arm64.md) |
| 3 — Journaux d'événements | **vérifié sur VM** | 50 derniers événements, filtres, pagination ; erreurs des 24 h en 0,05 s | x86_64 | [lot0-vm-windows-arm64.md](lot0-vm-windows-arm64.md) |
| 4 — Bureau distant | **vérifié sur VM** (en partie) | ouverture, bureau sécurisé, H.264 logiciel, injection sur l'écran de verrouillage, session rejointe ; **défauts D1 et D2** de la recette corrigés depuis (`97e7cfe`, `57963fd`), testés en CI, revérifiés sur la VM le 29/11/2026 dans Chrome (pile `rmm-*:d0ef5183ab0e`, agent livré inchangé) : « Aller-retour » affiché (3 à 12 ms), et deux spectateurs dans deux onglets ont chacun leur propre mesure | latence, charge, multi-écrans, UAC, consentement `prompt` : **x86_64 réelle exigée** | [lot4-bureau-distant.md](lot4-bureau-distant.md#résultats-sur-vm-arm64-2026-11-27) |
| 5 — Paquets et correctifs | **vérifié sur VM** (en partie) | correctif Windows KB4052623 (critère 4) ; winget Notepad++ et MSI 7-Zip 26.00 (critère 1, une machine) | groupe de machines, critères 2, 3, 5, 6, `.exe` ; x86_64 | [lot5-vm-windows-arm64.md](lot5-vm-windows-arm64.md) |
| 6 — Transfert de fichiers | **vérifié sur VM** (en partie, navigateur) | onglet **Fichiers** dans Chrome, le 29/11/2026, console et serveur `rmm-*:6d4445d39ac2`, agent livré sur la VM Windows 11 ARM64 : liste des racines et de `C:\`, navigation, création d'un dossier, téléversement d'un fichier aléatoire de 3 Mo (« empreinte vérifiée », SHA-256 identique sur la VM par `Get-FileHash`), téléchargement (SHA-256 identique sur le poste), suppression du fichier puis du dossier vide. Construit : agent `8acd8e9`, relais, API et console `d2f796a` ; tests automatisés : agent, relais, API (C3, rôles), bout en bout avec reprise après coupure (`crates/server/tests/files_e2e.rs`), console (`file-transfer.spec.ts`) | gros fichiers et reprise après coupure en réel, refus d'un dossier non vide, VM Linux, x86_64 | — |
| 7 — Amorçage en ligne de commande | **vérifié sur VM** (répétition) | installation complète selon `installation.md` sur une VM Debian 12 arm64 vierge, `bootstrap` par `console-admin` (6 éléments, rejoué sans création) | critère 4 et E7 : recette par un relecteur externe, sur un vrai domaine avec ACME | [installation-restauration-vm-linux.md](installation-restauration-vm-linux.md) |
| 8 — Signature de code | reporté | — | agents non signés (CDC, lot 8 reporté) | — |
| 9 — Agent Linux | **vérifié sur VM** (en partie) | `.deb` arm64 sur Debian 12 : installation, enrôlement, inventaire, commande `sh`, déploiement d'un `.deb`, reconnexion après restauration du serveur | terminal, transfert, bureau X11, `.rpm`, x86_64, autres distributions | [installation-restauration-vm-linux.md](installation-restauration-vm-linux.md) |
| 10 — Agent macOS | testé en CI seulement | — | jamais exécuté sur un Mac | — |
| 11 — Observabilité et exploitation | **vérifié en local** et **sur VM** (en partie) | **B3** : restauration complète en 15 s sur pile vierge, VM reconnectée (format 1) ; **B3 au format 2** (quatre archives) sur VM Linux : restauration en 14 s, agent reconnecté en 3 s, paquet restauré redéployé ; **E6** (CDC §7.3) : montée de version, agent reconnecté | métriques et journaux en exploitation ; restauration sur un second serveur avec changement de DNS ; migration du dépôt (sauvegarde.md § 11) | [sauvegarde-b3.md](sauvegarde-b3.md), [installation-restauration-vm-linux.md](installation-restauration-vm-linux.md) |
| 12 — Facturation | testé en CI seulement | — | aucune recette consignée | — |

Hors lots :

| Sujet | État | Recette |
|---|---|---|
| **Revue de sécurité S13** (revue finale par un modèle, lecture du code, sans test d'intrusion) : constats et traitement | compte rendu écrit, 2026-11-28 | [revue-securite-s13.md](revue-securite-s13.md) |
| Revue de fin de lot, constat **E6** (ProgramData préexistant de l'agent Windows, correctif `9798be2`) | **vérifié sur VM** | [securite-e6.md](securite-e6.md) |
| Auto-mise à jour de l'agent avec retour arrière (CDC §4.3 mécanisme 7, S6), dont le retour arrière garanti quand le binaire neuf échoue sous le SCM (gardien `rmm-agent-recovery`, ADR 0007) | **vérifié sur VM** (en partie, 2026-11-28, trois passes), aarch64 et x86_64 émulé : publication d'une version, campagne, **mise à jour réussie** (cas C : succès constaté seulement après la bascule, gardien désenregistré) ; plantage et blocage avant `StartServiceCtrlDispatcher` rattrapés en 180,8 s ; reprise après coupure brutale ; échec de démarrage = 7000/7009 sans 7031 ; **défauts n° 1 et n° 2** de la recette, corrigés et vérifiés sur VM (2e passe après `355a3eb` : succès seulement après la bascule, campagne `stopped` sur retour arrière) ; 3e passe après `57a189f` : gardien resté d'une mise à jour précédente désarmé avant l'armement, ou bascule refusée proprement s'il ne s'arrête pas. En CI : tests de l'agent et bout en bout serveur + agent Linux. **Non joués** : les cas 4 à 8 de la [procédure](../exploitation/binaires-agent.md#recette-sur-la-vm-windows) (binaire corrompu, plantage ou silence pendant la période d'essai, coupure pendant l'essai, rétrogradation). Reste aussi : machine x86_64 réelle | [retour-arriere-scm.md](retour-arriere-scm.md#résultats) |

## Défauts trouvés en recette

| Défaut | Recette | État |
|---|---|---|
| `rmm-agent.exe` dépendait de `VCRUNTIME140.dll` | lot 0 | corrigé (`681b2f8`) |
| `uninstall` lancé depuis le binaire installé laisse ce binaire | lot 0 | ouvert (le binaire est supprimé au redémarrage ; une réinstallation entre-temps n'est plus effacée : défaut n° 2 corrigé) |
| La console écrivait son audit dans son journal si elle démarrait avant les migrations Rust | lot 0 | corrigé (`e12beef`) |
| `restaurer.sh` échouait sur une pile vierge (`docker compose config` exige `.env`) | B3 | corrigé (`cdbf297`) |
| **D1** (recette lot 4) : `ping` du bureau distant sans `pong` | lot 4 | corrigé (`97e7cfe`, juste après la recette) ; chemin agent couvert depuis `57963fd` par un test du tube et de l'aiguillage de l'assistant et par le bout en bout (le `pong` vient de la vraie chaîne de capture) ; **revérifié sur la VM** le 29/11/2026 : « Aller-retour » affiché dans Chrome |
| **D2** (recette lot 4) : `input_seq` par spectateur, « dernier appliqué » par session | lot 4 | corrigé : `97e7cfe` (départ aléatoire par console, plus d'attribution à tort), puis `57963fd` (numéros rattachés à la jambe spectateur par le relais ; agent inchangé) ; testé en CI à deux spectateurs ; **vérifié sur la VM** le 29/11/2026 : deux onglets Chrome sur la même session, chacun sa mesure d'aller-retour (12 ms et 3 ms) |
| **N° 1** (recette du gardien) : le serveur clôt la cible en `succeeded` et la campagne en `completed` dès la connexion du candidat **en période d'essai** ; un retour arrière ultérieur ne rouvre pas la campagne (seuil d'arrêt inopérant), et sans rapport de l'ancien agent le faux succès reste | retour arrière SCM | corrigé (`355a3eb` : le candidat annonce `on_probation`, succès à la connexion de l'agent relancé ; échec tardif → seuil rejoué), **vérifié sur VM** (2026-11-28, 2e passe : A, B, C en aarch64, A et C en x86_64 émulé) |
| **N° 2** (recette du gardien) : après `uninstall` lancé depuis le binaire installé, une réinstallation est effacée au redémarrage suivant (suppression différée non annulée) | retour arrière SCM | corrigé (`2062532`, `d9066ba`), vérifié sur VM (2026-11-28) |
| **A** (recette VM Linux) : `deploy/compose/amorcage/` créé à root par Docker quand `console-admin` est lancé avant le `mkdir` (bind en syntaxe courte) | installation et restauration | corrigé (`af03015` : bind en syntaxe longue, `create_host_path: false`, un dossier absent est une erreur) ; non rejoué sur VM |
| **B** (recette VM Linux) : schéma des tables Better Auth dépendant de l'ordre de démarrage (`rmm` constaté, doc annonçait `public`) | installation | corrigé (`6013081`, ADR 0013 : schéma `auth` fixé par la console, tables d'une instance existante déplacées ; `d81da9f` : seules les tables reconnues à leurs colonnes sont déplacées). Déplacement **vérifié sur un vrai volume** (pile locale, images `6d4445d`, qui contiennent `6013081` mais pas `d81da9f` : 11 tables passées de `rmm` à `auth`, lignes conservées, sessions gardées ; [retour-arriere-scm.md, 2e passe](retour-arriere-scm.md#2e-passe-après-355a3eb--succès-côté-serveur-seulement-après-la-bascule)) ; le contrôle des colonnes de `d81da9f` n'est vérifié qu'en CI |
| **C** (recette VM Linux) : `restaurer.sh --materiel-seul --essai` prenait par défaut l'image `rmm-server` du `.env` ou `rmm-server:local`, pas celle de la sauvegarde | restauration | corrigé (`af03015` : image inscrite au manifeste signé d'abord), testé en CI (`backup-scripts`) ; non rejoué sur VM |
| Douze écarts de documentation (Docker, dépôt privé, `seve` absent du serveur, `/etc/rmm`, comptes d'exécution, mot de passe généré non mis au coffre…) | installation et restauration | corrigés dans la doc |
