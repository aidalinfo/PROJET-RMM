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

- **Poste x86_64** (2026-11-29) : VM **KVM Windows 11 Entreprise (évaluation) x64**, build 26300, sur un
  hyperviseur Proxmox à processeur AMD EPYC (virtualisation matérielle, pas d'émulation), 4 vCPU, 8 Go,
  sans GPU ; serveur : VM Debian 13 x86_64 sur le même réseau privé, pile de production
  `docker-compose.yml` (images amd64 de `d0ef518`) amorcée par `console-admin` ; agent `rmm-agent.exe`
  **x86_64** de `main`. Recette : [lot-x86_64-windows.md](lot-x86_64-windows.md).

> **Une VM ARM ne valide pas x86_64.** Ce qui est marqué « vérifié sur VM » sans autre précision l'est
> pour `aarch64-pc-windows-msvc`. La cible n°1 `x86_64-pc-windows-msvc` est vérifiée depuis le 29/11/2026
> sur une **VM KVM x86_64** (colonne « Vérifié sur la VM » : « x86_64 ») ; une VM sans GPU ni écran
> physique ne remplace pas un PC réel pour l'encodeur matériel, la latence « verre à verre » et le
> double écran.

## État par lot

Légende : **vérifié sur VM** (critères joués sur la VM ARM64, éventuellement en partie) ; **vérifié en local** (pile
sur le poste, parc = la VM) ; **testé en CI
seulement** (tests automatisés, aucune recette réelle consignée) ; **non vérifié** (ni l'un ni l'autre,
ou pas encore construit).

| Lot | État | Vérifié sur la VM | Reste à vérifier | Recette |
|---|---|---|---|---|
| 0 — Preuve de concept | **vérifié sur VM** | critères 1 à 8 ; **x86_64** : critères 1, 2, 7 (en ligne 2 s après `install`, 33 s après un redémarrage, 0,55 s après le redémarrage du serveur) | — | [lot0-vm-windows-arm64.md](lot0-vm-windows-arm64.md), [lot-x86_64-windows.md](lot-x86_64-windows.md) |
| 1 — Socle serveur et console | testé en CI seulement | API de la console utilisée par toutes les recettes | écrans de la console avec des données réelles | — |
| 2 — Commandes et terminal | **vérifié sur VM** (en partie) | exécution PowerShell en `SYSTEM` (critère 3 compris : processus enfant tué) ; terminal ConPTY en `SYSTEM` (critère 2) ; **x86_64** : les mêmes, plus le contexte `LoggedOnUser` en exécution et en terminal | critère 1 sur 10 machines | [lot0](lot0-vm-windows-arm64.md#vérifications-complémentaires), [terminal-vm-windows-arm64.md](terminal-vm-windows-arm64.md), [x86_64](lot-x86_64-windows.md#lot-2--commandes-et-terminal) |
| 3 — Journaux d'événements | **vérifié sur VM** | 50 derniers événements, filtres, pagination ; erreurs des 24 h en 0,05 s ; **x86_64** : les mêmes (erreurs des 24 h en 0,30 s par l'API) | — | [lot0-vm-windows-arm64.md](lot0-vm-windows-arm64.md), [lot-x86_64-windows.md](lot-x86_64-windows.md#lot-3--journaux-dévénements) |
| 4 — Bureau distant | **vérifié sur VM** (en partie) | ouverture, bureau sécurisé, H.264 logiciel, injection sur l'écran de verrouillage, session rejointe ; **défauts D1 et D2** de la recette corrigés depuis (`97e7cfe`, `57963fd`), testés en CI, revérifiés sur la VM le 29/11/2026 dans Chrome (pile `rmm-*:d0ef5183ab0e`, agent livré inchangé) : « Aller-retour » affiché (3 à 12 ms), et deux spectateurs dans deux onglets ont chacun leur propre mesure ; **x86_64** (KVM, H.264 logiciel, 1920×1080, 2 min de contenu animé) : 21 img/s, 2,8 Mbit/s, « Aller-retour » 6 ms et latence entrée → image 29 ms (médianes, réseau local ; 39 et 65 ms à distance), CPU de capture 19 % (19,8 % → 19,0 % avec un second technicien), UAC, Ctrl+Alt+Suppr, consentement `prompt`/`notify`/`none`, presse-papiers dans les deux sens, NAT sans port entrant, refus d'une IP non listée, deux écrans annoncés et assemblés (QXL) ; **défaut X2** corrigé depuis (`98360f1`), testé en CI, à revérifier sur la VM | visionneuse dans Chrome sur x86_64 ; latence « verre à verre » (B), encodeur matériel et vrai double écran : **PC physique** ; saisie du mot de passe sur l'écran de verrouillage ; P3 | [lot4-bureau-distant.md](lot4-bureau-distant.md#résultats-sur-vm-arm64-2026-11-27), [lot-x86_64-windows.md](lot-x86_64-windows.md#lot-4--bureau-distant) |
| 5 — Paquets et correctifs | **vérifié sur VM** (en partie) | correctif Windows KB4052623 (critère 4) ; winget Notepad++ et MSI 7-Zip 26.00 (critère 1, une machine) ; **x86_64** : MSI, correctif KB5007651, winget (défaut **X1** corrigé, `bbb8601`, vérifié sur la VM x64 : sans argument et source `msstore` déclarée) | groupe de machines, critères 2, 3, 5, 6, `.exe` | [lot5-vm-windows-arm64.md](lot5-vm-windows-arm64.md), [lot-x86_64-windows.md](lot-x86_64-windows.md#lot-5--paquets-et-correctifs) |
| 6 — Transfert de fichiers | **vérifié sur VM** (en partie, navigateur) | onglet **Fichiers** dans Chrome, le 29/11/2026, console et serveur `rmm-*:6d4445d39ac2`, agent livré sur la VM Windows 11 ARM64 : liste des racines et de `C:\`, navigation, création d'un dossier, téléversement d'un fichier aléatoire de 3 Mo (« empreinte vérifiée », SHA-256 identique sur la VM par `Get-FileHash`), téléchargement (SHA-256 identique sur le poste), suppression du fichier puis du dossier vide. Construit : agent `8acd8e9`, relais, API et console `d2f796a` ; tests automatisés : agent, relais, API (C3, rôles), bout en bout avec reprise après coupure (`crates/server/tests/files_e2e.rs`), console (`file-transfer.spec.ts`) ; **x86_64** : fichier de 600 Mo dans les deux sens, empreintes identiques, reprise au décalage après coupure côté client, transfert terminé malgré 27 s puis 2 min de lien réseau coupé sur le poste, refus de supprimer un dossier non vide (`not_empty`), ~60-70 Mo/s en réseau local | onglet Fichiers dans Chrome sur x86_64, reprise applicative après une vraie coupure (la connexion a survécu), VM Linux | [lot-x86_64-windows.md](lot-x86_64-windows.md#lot-6--transfert-de-fichiers) |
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
| Auto-mise à jour de l'agent avec retour arrière (CDC §4.3 mécanisme 7, S6), dont le retour arrière garanti quand le binaire neuf échoue sous le SCM (gardien `rmm-agent-recovery`, ADR 0007) | **vérifié sur VM** (en partie, 2026-11-28, trois passes), aarch64 et x86_64 émulé : publication d'une version, campagne, **mise à jour réussie** (cas C : succès constaté seulement après la bascule, gardien désenregistré) ; plantage et blocage avant `StartServiceCtrlDispatcher` rattrapés en 180,8 s ; reprise après coupure brutale ; échec de démarrage = 7000/7009 sans 7031 ; **défauts n° 1 et n° 2** de la recette, corrigés et vérifiés sur VM (2e passe après `355a3eb` : succès seulement après la bascule, campagne `stopped` sur retour arrière) ; 3e passe après `57a189f` : gardien resté d'une mise à jour précédente désarmé avant l'armement, ou bascule refusée proprement s'il ne s'arrête pas. En CI : tests de l'agent et bout en bout serveur + agent Linux. **x86_64 (KVM, 2026-11-29)** : mise à jour réussie en 14 s, cas 4 (binaire corrompu : `rejected`, campagne `stopped`), 5 (plantage au démarrage : `rolled_back`) et 8 (rétrogradation) de la [procédure](../exploitation/binaires-agent.md#recette-sur-la-vm-windows). **Non joués** : cas 6 et 7 (silence ou coupure pendant la période d'essai : aucun exécutable de Windows 11 26300 ne reste en vie lancé ainsi, il faut un exécutable de recette dédié) | [retour-arriere-scm.md](retour-arriere-scm.md#résultats), [lot-x86_64-windows.md](lot-x86_64-windows.md#auto-mise-à-jour) |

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
| **X1** (recette x86_64) : winget échoue (`0x8A15005E`) quand la source `msstore` est en erreur, l'agent ne précisant pas `--source winget` (App Installer 1.21 de l'image Windows 11 Entreprise 26300) | lot 5 | corrigé (`bbb8601`) : `--source winget` par défaut, source précisée par version (`msstore`…), ADR 0005 décision 4 ; testé en CI, **vérifié sur la VM x64** le 29/11/2026 (panne `msstore` reproduite : échec de l'ancien agent, succès du nouveau sans argument ; source `msstore` déclarée installée), [lot-x86_64-windows.md](lot-x86_64-windows.md#revérification-des-défauts-x1-et-x2) |
| **X2** (recette x86_64) : un spectateur qui arrive pendant le bureau sécurisé n'en est pas informé (`desktop_changed` émis seulement au changement) | lot 4 | corrigé (`98360f1`, dans le relais : dernière annonce rejouée au spectateur qui arrive, et au spectateur en retard qui repart d'une image clé, `0c08954`), testé en CI ; **vérifié sur la VM x64** le 29/11/2026 pour le spectateur qui rejoint pendant Ctrl+Alt+Suppr (`desktop_changed: secure` avant l'image clé, retour au bureau normal diffusé aux deux) ; spectateur en retard non provoqué sur la VM, [lot-x86_64-windows.md](lot-x86_64-windows.md#revérification-des-défauts-x1-et-x2) |
| Douze écarts de documentation (Docker, dépôt privé, `seve` absent du serveur, `/etc/rmm`, comptes d'exécution, mot de passe généré non mis au coffre…) | installation et restauration | corrigés dans la doc |
