# CLAUDE.md — PROJET-RMM

Plateforme libre d'administration et de prise en main à distance du parc : agent et services serveur en
Rust, console Nuxt 4. **La spécification est `docs/CDC.md` : elle fait foi.** La maquette de la console
(`maquette/Modernisation-MeshCentral.zip`, `myIT Prototype.dc.html`) fait foi pour l'interface.

## Règles non négociables

- **Non-objectifs (CDC §2.2, N1 à N10) refusés par défaut.** Pas de ticketing, CMDB, supervision, AMT,
  moteur de script dans l'agent, application de bureau… Rouvrir un non-objectif = demander au
  commanditaire, jamais glisser.
- **Pas de code transposé depuis MeshCentral ni RustDesk** (CDC §4.2). On documente un mécanisme dans
  `docs/reference/` avec ses sources `fichier:ligne`, puis on écrit notre propre code. Tout emprunt est
  une décision tracée, attribuée dans le fichier et dans `NOTICE`.
- **Cloisonnement multi-organisations (CDC §7.5).** Toute requête porte une organisation ; le filtrage est
  dans la couche d'accès aux données ; **le test d'étanchéité C3 tourne à chaque CI** et couvre chaque
  type de ressource. Ajouter une ressource sans l'ajouter au test C3 est un défaut bloquant. « Tourne à
  chaque CI » : appelé par chaque `seve test` et chaque gate, sans `if:` ni filtre de chemins ; Sève n'en
  reprend le résultat que si son empreinte (crates et dépendances, migrations, `Cargo.lock`, toolchain) est
  inchangée depuis un succès (décision du commanditaire, 2026-11-28 ; docs/exploitation/ci.md).
- **Tests obligatoires dans chaque lot** (CDC §6.1). Pas de `catch` vide : en Rust, pas de `let _ =` sur un
  `Result`, pas d'`unwrap()` hors tests (lints du workspace).
- **Aucun secret dans le code ni en argument de ligne de commande** (S11).
- **Lot 8 (signature de code)** : **Linux reporté**, agent non signé ; la chaîne de production des binaires
  garde une étape de signature configurable, désactivée par défaut, documentée avec la chaîne de construction
  des binaires. **Windows : signé par Azure Artifact Signing** (profil `pulsemyit-public`, éditeur
  `CN=PULSE MyIT`, horodaté ; jsign et osslsigncode figés ; secrets de livraison `RMM_WINDOWS_SIGNING_*`,
  ADR 0032) ; sans les secrets, construction verte et binaire non signé, **sauf au tag `v*`** (rouge), et
  `publish-agents.mjs` refuse de publier un exe non signé tant que `build/agent-windows/signature-azure.conf`
  existe. **macOS : signé par un certificat interne stable** (`rcodesign`, secrets de
  livraison `RMM_MACOS_SIGNING_*`, ADR 0017), **sans Developer ID ni notarisation** (Gatekeeper avertit) ;
  sans les secrets, la construction reste verte et le binaire non signé. **Mises à jour automatiques :
  signature détachée Ed25519** vérifiée par l'agent (ADR 0044 ; clés publiques dans
  `crates/agent/update-keys.txt`, secret de livraison `RMM_AGENT_UPDATE_SIGNING_KEY`), Android excepté.

## Arborescence (CDC §4.7.1)

```
Cargo.toml            workspace Cargo (crates/*), lints partagés
rust-toolchain.toml   Rust figé + cibles Windows pour `cargo check`
pnpm-workspace.yaml   apps/*, packages/*
apps/console/         Nuxt 4 + Nuxt UI 4 + Better Auth (Nitro)
crates/protocol/      types du protocole agent ⇄ serveur (tout en dépend)
crates/agent*/        agent (service SYSTEM) et implémentations par OS
crates/server-*/      gateway (agents), relay, tasks (planificateur), api (console)
packages/shared/      types TypeScript partagés
docs/adr/             décisions d'architecture (D1 à D8 du CDC §14.2)
docs/reference/       notes d'étude des implémentations de référence
```

Noms de paquets Rust : `rmm-<dossier>` (nom de code tant que le nom du produit n'est pas arrêté, CDC §5).

## Exécuter : jamais en local, toujours par Sève

- `seve test` : lance `.seve/workflows/tache.yml` (fmt, clippy, tests Rust, clippy Windows, typecheck et
  tests TypeScript). C'est aussi ce que vérifie la gate du land (`ci.yml`).
- Images et binaires de l'agent : **pas** à chaque intégration. `seve ci dispatch <workflow>.yml` (recette),
  tag `v*` (release), construction sans artefact chaque nuit ; puis `seve ci download` (docs/exploitation/ci.md).
- `seve run -- '<commande>'` : toute autre commande. Les runners **n'ont pas de Rust sur l'hôte** :
  `cargo` n'existe que dans les workflows (`seve/setup-rust@v1`). Pour une commande cargo ponctuelle,
  passer par un workflow `workflow_dispatch` ou par `seve test`.
- **Régénérer `pnpm-lock.yaml`** après un changement de dépendance : sur le serveur avec
  `seve run --registry -- 'pnpm install --lockfile-only >&2 && cat pnpm-lock.yaml'`, puis rapatrier. Le
  `setup` (`--frozen-lockfile`) échoue avant la commande tant que le lockfile est périmé : le neutraliser le
  temps du job (`setup: "true"`), puis le remettre.
- `Cargo.lock` est engagé ; la CI tourne en `--locked`. Après un ajout de dépendance Rust, le régénérer
  par un job (`cargo generate-lockfile`) et le rapatrier.
- pnpm : `packageManager` épinglé sur la version présente sur les runners (corepack ne peut rien télécharger).

## Windows : ce que la CI vérifie, ce qu'elle ne vérifie pas

- La CI compile le workspace pour `x86_64-pc-windows-msvc` avec clippy (types et API du crate `windows`),
  **sans édition des liens** : les runners n'ont ni linker MSVC ni mingw.
- Les crates à code C (ring, aws-lc) ne se vérifient pas ainsi pour une cible MSVC : le code Windows de
  l'agent utilise rustls avec un fournisseur cryptographique en Rust pur, ou la vérification Windows passe
  par l'image de construction.
- Les `.exe` sont produits par la chaîne de construction des binaires (image Docker, `seve/docker-build`),
  signés par Azure Artifact Signing quand le run reçoit les secrets (ADR 0032). La validation fonctionnelle
  se fait sur une VM Windows pilotée depuis le poste du développeur ; les mesures du lot 4 exigent une machine x86_64 réelle.

## Conventions

- Conventional Commits, en français (`feat(agent): …`, `fix(console): …`). Le titre de la tâche Sève devient
  le message du commit : le renommer avant `seve land`.
- i18n FR/EN pour toute chaîne de la console, sans chaîne en dur.
- Commentaires et documentation en français ; identifiants de code en anglais.
- Une décision structurante = un ADR dans `docs/adr/NNNN-titre.md` (contexte, options, test réel, décision).

## Release (docs/exploitation/release.md)

- **Saut de version SemVer**, déduit des Conventional Commits intégrés depuis le dernier tag `v*` :
  changement incompatible (`!` ou `BREAKING CHANGE`) → majeure ; au moins un `feat` → mineure
  (`0.3.3` → `0.4.0`) ; seulement `fix`, `perf`, `docs`, `chore`… → correctif (`0.4.0` → `0.4.1`). Tant
  que la version est en `0.x`, un changement incompatible monte la mineure, sauf décision contraire du
  commanditaire. Une seule version pour tout le produit (`node tools/release/version.mjs <version>`).
- **Agents mis à jour dès que leur code change.** Si un commit depuis le dernier tag touche `crates/agent*`
  ou `crates/protocol`, la release ne s'arrête pas aux images : pousser le tag `v<version>` sur le commit
  intégré (construit les agents Windows, Linux, macOS), puis rappeler à l'humain la publication des
  binaires (`tools/release/publish-agents.mjs`, jeton d'administrateur) et les campagnes de mise à jour.
- **Serveur d'abord, agents ensuite** : la passerelle refuse un agent plus récent qu'elle. Ne lancer les
  campagnes de mise à jour des agents qu'une fois les images de la version déployées.
