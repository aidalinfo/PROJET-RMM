# Recette — retour arrière garanti quand le binaire neuf échoue sous le SCM (Windows)

- **Statut** : **jouée le 2026-11-28** sur la VM ARM64, en aarch64 et en x86_64 émulé (voir « Résultats ») :
  les quatre cas passent sur les deux architectures ; **deux défauts** et des écarts de la procédure
  consignés. Reste à rejouer sur une machine x86_64 réelle.
- **Mécanisme** : [ADR 0007](../adr/0007-auto-mise-a-jour.md), « Gardien du retour arrière (Windows) »
- **Poste visé** : VM Windows 11 ARM64 (même VM que le [lot 0](lot0-vm-windows-arm64.md)), joué deux
  fois : binaire **aarch64** natif, puis binaire **x86_64** sous l'émulation x64 de Windows 11 ARM
- **Serveur** : pile `deploy/compose` en mode local, clients de [`tools/recette/`](../../tools/recette/README.md)

> Une VM ARM, même avec l'émulation x64, ne remplace pas une machine x86_64 réelle (cible n°1). À
> rejouer sur une machine x86_64 avant de déclarer le mécanisme vérifié pour cette cible.

## Ce que l'on prouve

Le trou comblé : un candidat qui **réussit sa période d'essai** (mode `run`, enfant de l'ancien agent)
mais qui **échoue seulement sous le gestionnaire de services** après la bascule. Deux formes, exigées :

| Cas | Échec simulé | Ce qui le rattrape |
|---|---|---|
| A — plantage au démarrage | le processus sort en erreur (code 3) **avant** `StartServiceCtrlDispatcher` | le gardien `rmm-agent-recovery` |
| B — ne démarre jamais | le processus attend sans fin **avant** `StartServiceCtrlDispatcher` ; le SCM abandonne au bout de 30 s (erreur 1053) | le gardien `rmm-agent-recovery` |

Plus deux contrôles : le gardien est désenregistré après une mise à jour **réussie** (cas C), et il
reprend après une coupure de courant pendant sa surveillance (cas D).

## 1. Le binaire de recette : un échec qui n'existe que sous le SCM

Le binaire candidat est construit avec la **feature Cargo `recette`** de `rmm-agent-windows-host`
(`crates/agent-windows-host/src/recette.rs`). Dans ce seul binaire, et **seulement en mode
`service`**, avant l'appel à `StartServiceCtrlDispatcher`, la variable d'environnement
`RMM_RECETTE_SCM` choisit l'échec :

| `RMM_RECETTE_SCM` | Effet en mode `service` | Effet en mode `run` (période d'essai) |
|---|---|---|
| `exit` | sortie immédiate, code 3 (cas A) | aucun : l'essai réussit |
| `hang` | attente sans fin (cas B) | aucun : l'essai réussit |
| absente ou autre | démarrage normal | aucun |

**Pourquoi ce n'est jamais actif en production.** Le code est derrière `#[cfg(feature = "recette")]` :
sans la feature, il n'est **pas compilé du tout** dans le binaire (la variable n'est même pas lue). La
feature n'est pas dans `default`, la chaîne de construction livrée (`agent-windows.yml`) ne la passe
pas et **vérifie** après chaque construction qu'aucun binaire livré ne contient le code de recette
(garde `check-dist.sh livre`). Seul le workflow à la demande `agent-windows-recette.yml` l'active
(`CARGO_FEATURES=recette`, « ATTENTION : features recette … » dans le journal de construction), avec
une version de pré-version distincte et un artefact au nom distinct (`agent-windows-recette`). Un binaire de recette
écrit en tête de `logs\agent.log` : « binaire de RECETTE (feature « recette ») : ne jamais le
déployer ». Une variable posée par erreur sur un poste de production est donc sans effet.

**Pourquoi l'essai réussit quand même.** L'ancien agent (version N, binaire livré, sans la feature)
lance le candidat en mode `run` : ce mode n'appelle jamais la fonction de recette. Le candidat se
connecte, écrit le témoin, la bascule a lieu. L'échec ne se produit qu'ensuite, quand le SCM lance le
candidat en mode `service`.

**Comment la variable atteint le service.** Par la valeur `Environment` (REG_MULTI_SZ) de la clé du
service principal, lue par le SCM à chaque lancement du processus du service (pas besoin de modifier
l'environnement de la machine). L'ancien agent N l'a aussi, mais l'ignore (pas de feature) ; son
enfant d'essai en hérite, mais le mode `run` l'ignore.

## 2. Préparer

Prérequis : la pile locale, `tools/recette/api.sh` connecté (`./api.sh login`), la VM enrôlée.

1. **Version N** = le binaire livré de `main` après l'intégration de ce changement (run
   `agent-windows` lancé à la demande sur `main` : il ne tourne plus à chaque intégration,
   `docs/exploitation/ci.md`) :
   ```bash
   seve ci dispatch agent-windows.yml                 # puis repérer le run : seve ci runs --workflow agent-windows.yml
   seve ci download <run agent-windows de main> -n agent-windows -D dist-N
   ```
   Il doit contenir le gardien : c'est l'**ancien** agent qui l'enregistre. Un agent antérieur à ce
   changement ne le fait pas.
2. Sur la VM (invite **administrateur**), installer N (procédure : `docs/exploitation/binaires-agent.md`
   §5). Pour le passage x64 : installer `dist-N/x86_64-pc-windows-msvc/rmm-agent.exe` (il tourne sous
   l'émulation ; il annonce `x86_64`). Vérifier :
   ```powershell
   sc.exe qc rmm-agent              # "C:\Program Files\rmm\rmm-agent.exe" service
   sc.exe qfailure rmm-agent        # RESTART 5000 / 30000 / 60000 ms, RESET 86400
   sc.exe qc rmm-agent-recovery     # FAILED 1060 : le gardien n'existe pas hors mise à jour
   ```
3. **Version N+1 de recette**, construite par Sève à la demande (aucune construction locale) :
   ```bash
   seve ci dispatch agent-windows-recette.yml          # rend l'identifiant du run
   seve ci watch <run>                                 # ~15 min ; code 0 attendu
   seve ci download <run> -n agent-windows-recette -D dist-recette
   V=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' dist-recette/manifest.json); echo "$V"
   ```
   Le workflow prend la version livrée du commit, ajoute 1 au correctif et un suffixe horodaté
   (`0.1.0` → `0.1.1-recette.20261128104500`) : strictement supérieure à N, différente à chaque run.
   Elle n'est réécrite que dans la copie de travail du job, jamais dans le dépôt. Le job vérifie que
   les deux binaires contiennent le code de recette (`check-dist.sh recette`) et que le manifeste porte
   cette version. Binaires : `dist-recette/aarch64-pc-windows-msvc/rmm-agent.exe` et
   `dist-recette/x86_64-pc-windows-msvc/rmm-agent.exe`. **Ne jamais les déployer ailleurs que sur la VM
   de recette.**

   Une version publiée sert à plusieurs cas : chaque cas est une **nouvelle campagne** vers la même
   version `V` (après un retour arrière, la machine est revenue à N). Si le serveur refusait une
   seconde campagne vers `V`, relancer le dispatch pour obtenir une nouvelle version.
4. Repères :
   ```bash
   export RMM_ENV_FILE=/chemin/vers/deploy/compose/.env RMM_INSECURE=1   # pile locale seulement
   ./api.sh login
   M=<id de la machine de la VM>            # ./api.sh GET /api/v1/machines
   A=aarch64                                # x86_64 pour le passage sous émulation
   ```

## 3. Publier et lancer une mise à jour de recette

Pour la version `V` du binaire de recette (`manifest.json` de l'artefact) :

```bash
# Une seule fois par version et par architecture (409 ensuite : c'est normal).
./api.sh PUT "/api/v1/agent-releases?version=$V&os_family=windows&arch=$A&file_name=rmm-agent.exe" \
  @dist-recette/$A-pc-windows-msvc/rmm-agent.exe          # 201 ; sha256 = manifest.json
./api.sh POST /api/v1/agent-update-campaigns \
  "{\"name\":\"recette $V\",\"version\":\"$V\",\"machine_ids\":[\"$M\"],\"rollback_after_secs\":60}"
./api.sh GET /api/v1/agent-update-campaigns/<id>          # toutes les 10 s
```

`rollback_after_secs` = 60 : délai du gardien = 60 + 120 = **180 s sans signe de vie**.

Commandes d'observation sur la VM (PowerShell administrateur), à lancer pendant tout le cas :

```powershell
sc.exe qc rmm-agent ; sc.exe query rmm-agent ; sc.exe qc rmm-agent-recovery ; sc.exe query rmm-agent-recovery
Get-Content C:\ProgramData\rmm\update.json
Get-ChildItem 'C:\Program Files\rmm'
Get-Process rmm-agent* | Select-Object Id, Path, StartTime
Get-Content C:\ProgramData\rmm\logs\agent-recovery.log -Tail 30 -Wait
Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Service Control Manager'; StartTime=(Get-Date).AddMinutes(-15)} |
  Where-Object { $_.Message -match 'rmm-agent' } | Format-Table TimeCreated, Id, Message -Wrap
```

## 4. Cas A — plantage avant `StartServiceCtrlDispatcher`

1. Poser la variable sur le service principal (avant la campagne) :
   ```powershell
   Set-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Services\rmm-agent -Name Environment `
     -Type MultiString -Value 'RMM_RECETTE_SCM=exit'
   ```
   (Le SCM ne la lit qu'au prochain lancement : l'agent N en cours ne la voit pas, ce qui est sans
   importance, il l'ignorerait.)
2. Publier `V` (si ce n'est déjà fait) et lancer une campagne vers `V` (§3).
3. **Attendu, dans l'ordre :**
   - campagne : `sent` → `downloading` → `verified` ; pendant l'essai, `rmm-agent-$V.exe run
     --config …` tourne et écrit `logs\agent-probation.log` (connexion réussie) ;
   - **bascule** : `sc.exe qc rmm-agent` désigne `"C:\Program Files\rmm\rmm-agent-$V.exe" service` ;
     `sc.exe qc rmm-agent-recovery` existe : `"C:\Program Files\rmm\rmm-agent.exe" recover`,
     `AUTO_START`, `LocalSystem`, état `RUNNING` ; `update.json` en `"phase": "committed"`, `"boots": 0` ;
     `agent-recovery.log` : « gardien du retour arrière : surveillance du nouvel agent » ;
   - le SCM lance le nouveau binaire, qui sort aussitôt (code 3) ; `logs\agent.log` montre « binaire
     de RECETTE » puis « recette : sortie en erreur avant StartServiceCtrlDispatcher » ;
     `update.json` garde **`"boots": 0`** (le binaire n'atteint jamais notre code) ;
   - **noter les événements du SCM** pour `rmm-agent` : 7000/7009 (échec de démarrage) attendus, et
     **aucun 7031 « action corrective »** ni relance par les actions de récupération. C'est le constat
     qui justifie le gardien (ADR 0007) ; s'il y a des relances, les consigner (elles ne changent rien :
     `boots` reste à 0) ;
   - **environ 180 s après la bascule** : `agent-recovery.log` montre « le nouvel agent ne donne aucun
     signe de vie : retour à l'ancien binaire », puis « ancien binaire remis, service relancé » ;
     `sc.exe qc rmm-agent` redevient `"C:\Program Files\rmm\rmm-agent.exe" service`, état `RUNNING` ;
   - l'ancien agent redémarré rapporte le retour : campagne `rolled_back`, cause « le nouvel agent n'a
     pas confirmé sa connexion après la bascule » ; `GET /api/v1/machines/$M` : `agent_version` = N ;
   - **nettoyage** : `sc.exe qc rmm-agent-recovery` → `FAILED 1060` (gardien désenregistré),
     `update.json` absent, `C:\Program Files\rmm\` ne contient plus que `rmm-agent.exe` (si le fichier
     du candidat était encore verrouillé, il disparaît au démarrage suivant de l'agent).
4. Retirer la variable : `Remove-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Services\rmm-agent -Name Environment`.

## 5. Cas B — le service ne démarre jamais (blocage, erreur 1053)

Même déroulé avec `RMM_RECETTE_SCM=hang` et une nouvelle campagne vers `V`. **Attendu** en plus du cas A :

- après la bascule, `sc.exe query rmm-agent` reste `START_PENDING` environ 30 s, puis le SCM abandonne
  (événements 7009 « délai de 30000 ms » et 7000, erreur 1053) ; le processus
  `rmm-agent-$V.exe` peut **rester vivant** (`Get-Process rmm-agent*`) ;
- `"boots": 0` dans `update.json` ;
- vers 180 s : restauration par le gardien ; `agent-recovery.log` montre en plus « processus du
  binaire remplacé terminé » (le processus figé est terminé), puis le service repart sur
  `rmm-agent.exe` ; plus aucun processus `rmm-agent-$V.exe` ;
- campagne `rolled_back`, gardien désenregistré, répertoire propre, comme au cas A.

## 6. Cas C — mise à jour réussie : le gardien disparaît

Sans variable `Environment`, lancer une campagne vers `V` (le binaire de recette démarre
normalement sans la variable). **Attendu** : bascule, gardien `RUNNING` pendant quelques
secondes, puis, à la première connexion du nouvel agent : campagne `succeeded`, `sc.exe qc
rmm-agent-recovery` → `FAILED 1060`, `update.json` absent, `C:\Program Files\rmm\` ne contient plus que
`rmm-agent-$V.exe` (l'ancien binaire, image du gardien, est supprimé **après** l'arrêt du
gardien). `sc.exe qfailure rmm-agent` : toujours RESTART 5000 / 30000 / 60000 (réécrites à la bascule).

Revenir ensuite à N (désinstaller, réinstaller N) avant les cas suivants : le gardien ne doit être
armé que par un ancien agent **livré**.

## 7. Cas D — coupure pendant la surveillance

Rejouer le cas A (nouvelle campagne vers `V` ; si la machine est restée sur `V` après le cas C, la
remettre d'abord sur N) et **couper la VM brutalement** environ 60 s après la
bascule (avant les 180 s). **Attendu** au redémarrage : le gardien démarre avec la machine (démarrage
automatique) ; le SCM relance le binaire de recette, qui sort encore ; 180 s après le démarrage du
gardien (il repart de zéro, sans état sur disque), restauration, puis `rolled_back` et nettoyage comme
au cas A.

## 8. Contrôles complémentaires

- **Désinstallation pendant une surveillance** : pendant un cas A, avant les 180 s,
  `& 'C:\Program Files\rmm\rmm-agent.exe' uninstall` → le gardien est arrêté et supprimé **avant**
  le service et les binaires (`sc.exe qc rmm-agent-recovery` → 1060).
- **`recover` lancé à la main** : `& 'C:\Program Files\rmm\rmm-agent.exe' recover` → refus « réservé
  au gestionnaire de services », aucun effet. `recover --purge` ou tout autre argument → erreur
  d'usage.
- **Journal altéré** (optionnel) : pendant un cas A, remplacer dans `update.json` le chemin
  `previous` par `C:\Windows\System32\cmd.exe` → le gardien écrit « état douteux, rien n'est touché »
  et sort ; le service reste sur le binaire de recette (remettre la machine en état : `uninstall`,
  réinstaller N).

## Résultats

- **Date** : 2026-11-28, de 12:25 à 13:00 (heure locale de la VM, UTC+1).
- **Poste** : VM Windows 11 Pro ARM64 build 26300.9457, QEMU (HVF) sur Mac M5, 4 vCPU, 6 Go.
- **Serveur** : pile `deploy/compose` locale (images `rmm-*:dcb2aa61eb9a`), API par
  `tools/recette/api.sh`.
- **Version N** : `0.1.0`, commit `57090cf`, run `r_htvw1mihcq3mntgc` (`agent-windows` sur `main`).
  sha256 aarch64 `1ae64384…dfea6853`, x86_64 `a5cbbc1e…3622e9c` (`manifest.json`, recalculés).
- **Binaire de recette** : run `r_mmeak7jff0u5ihqz` (`agent-windows-recette`), version
  `0.1.1-recette.20261128111521` (`V` ci-dessous), même commit. sha256 aarch64
  `f2f9bc322fea167b8fa60a15954584a9e338bf92402f8209740ef574656eae19`, x86_64
  `1be6fc469aaf0c8ad032d4d58cd0b2c41e51cc8c2e935b5e1ca4e438835792a4` : identiques au manifeste et à
  l'empreinte calculée par le serveur à la publication (releases `49f6bce3…` et `76a29ea3…`,
  **retirées** après la recette).
- **Machine** : `53a2aaad-b020-41eb-961c-ed2c01d2498a` (même machine tout du long : la réinstallation
  garde l'identité). Avec N x86_64, elle annonce `arch = x86_64` (émulation x64 de Windows 11 ARM).
- **Mesures** : `agent*.log` en UTC (`Z`), événements du SCM et relevés `obs` en heure locale (UTC+1).
  Délai du gardien = du « surveillance du nouvel agent » au « aucun signe de vie »
  (`agent-recovery.log`). Relevés toutes les ~5 s (`sc`, `update.json`, processus, campagne).
  Chaque cas a sa campagne (`rollback_after_secs` = 60), remise à N avant le suivant.

| Cas | aarch64 | x86_64 (émulation) | Constats (événements SCM, délais mesurés) |
|---|---|---|---|
| A — plantage avant le SCM | **OK** (campagne `187ca0f3`) | **OK** (`6809aa92`) | aarch64 : bascule et gardien enregistré à 11:28:01.37Z (7045) ; le SCM lance `V` 5 s plus tard (11:28:06.41Z), sortie code 3 → **7000** (« n'a pas répondu assez vite », soit 1053, pas 1067) et **7009** (30000 ms) à la même seconde ; **aucun 7031 ni relance** ensuite ; `boots` = 0 ; restauration à **180,8 s** (11:31:02.19Z) ; ancien agent connecté 11:31:02.26Z ; cible `rolled_back` 11:31:02.30Z, cause « le nouvel agent n'a pas confirmé sa connexion après la bascule » ; gardien désenregistré, `update.json` absent, `rmm-agent.exe` seul. x86_64 : identique, restauration à **180,9 s**. |
| B — blocage, 1053 | **OK** (`065e6b10`) | **OK** (`93402fa4`) | aarch64 : relance par le SCM **30 s** après la bascule (2ᵉ échec du jour, voir plus bas) ; `START_PENDING` relevé de 12:32:54 à 12:33:18 ; **7000** + **7009** (30000 ms) à 12:33:21 ; **le SCM a lui-même terminé le processus figé** (`rmm-agent-V.exe` absent dès 12:33:22) ; aucun 7031 ni relance ; `boots` = 0 ; restauration à **180,8 s** ; plus aucun `rmm-agent-V.exe` ; `rolled_back`, nettoyage complet. x86_64 : identique (processus disparu à 12:51:11), **180,8 s**. |
| C — succès, gardien désenregistré | **OK** (`5c35ceee`) | **OK** (`0e72e19f`) | aarch64 : relance par le SCM **60 s** après la bascule (3ᵉ échec du jour) : gardien `RUNNING` pendant 60 s ; nouvel agent connecté 11:37:11.22Z ; gardien arrêté (`Interrupted`) 11:37:11.22Z, désenregistré 11:37:11.73Z, puis « mise à jour confirmée » ; `rmm-agent-V.exe` seul dans le répertoire (l'ancien supprimé après l'arrêt du gardien) ; `qfailure` : RESTART 5000 / 30000 / 60000, RESET 86400. x86_64 : identique (désenregistré 11:54:41.94Z). |
| D — coupure pendant la surveillance | **OK** (`68dc6f16`) | **OK** (`daa5076e`) | aarch64 : bascule 12:38:00, `kill -9` de QEMU à 12:39:03 (**~63 s** après) ; au démarrage, événement 41 (arrêt non propre) à 12:39:09 ; gardien relancé avec la machine (11:39:12.35Z) ; le SCM relance `V`, qui sort : **7000** + **7009 (45000 ms**, délai de démarrage de la machine) ; aucun 7031 ; restauration **180,8 s** après le démarrage du gardien (252 s après la bascule) ; `rolled_back` 11:42:14Z ; nettoyage complet. x86_64 : coupure ~62 s après la bascule, restauration **180,9 s** après le redémarrage du gardien. |
| Désinstallation, `recover` à la main | **OK**, avec **défaut n° 2** | `recover` : **OK** ; désinstallation non rejouée | Désinstallation (aarch64, `96946124`) 30 s après la bascule, depuis `C:\Program Files\rmm\rmm-agent.exe` : gardien arrêté (11:43:42.11Z) et **désenregistré (11:43:42.61Z) avant** la suppression du service et des binaires ; `rmm-agent-V.exe` supprimé ; `rmm-agent.exe` (en cours d'exécution) programmé au redémarrage ; `update.json` gardé (identité gardée) : à la réinstallation de N, l'ancien agent rapporte `rolled_back`. **`recover` à la main** (deux architectures) : refus, code 1, « gardien du retour arrière impossible : gestionnaire de services : IO error in winapi call (ce mode est réservé au gestionnaire de services) », aucun effet ; `recover --purge` : « option : sans objet pour « recover » » + usage, code 2 ; `recover x` : « argument inconnu : x », code 2. |
| Journal altéré (optionnel) | **OK** (`bc0b3ca6`), voir **défaut n° 1** | non rejoué | `previous` remplacé par `cmd.exe` 10 s après la bascule : **2 s plus tard**, le gardien écrit « état douteux, rien n'est touché » (« bascule inattendue ») et sort (`LeftAlone`, désenregistré). Le service reste sur `V`, arrêté (7000/7009, aucune relance). Remise en état : réinstallation de N, qui efface le journal « illisible » **sans rapporter de retour arrière** : la cible reste `succeeded` (faux succès définitif, défaut n° 1). |

### Constats SCM

- **Échec de démarrage = 7000 + 7009, jamais 7031.** Sur les dix échecs de démarrage observés (A, B
  et D sur les deux architectures, dont deux au démarrage de la machine après la coupure, plus la
  désinstallation et le journal altéré), le SCM journalise 7000 (« n'a pas répondu assez vite », 1053) et 7009 (délai de
  30000 ms, 45000 ms au démarrage de la machine), **sans action corrective ni relance**. Même pour une
  sortie immédiate (A), c'est 1053 et non 1067, et les deux événements tombent à la même seconde que
  la sortie. C'est le constat qui justifie le gardien (ADR 0007).
- **Les seuls 7031 viennent de l'ancien agent**, qui sort exprès en erreur pour se faire relancer sur
  le nouveau binaire (7024 « Fonction incorrecte » + 7031). Leur compteur **s'accumule** sur la
  période de remise à zéro (86400 s) : « 1 fois → 5000 ms », « 2 fois → 30000 ms », « 3 fois →
  60000 ms ». Une réinstallation (nouveau service) le remet à zéro. D'où les délais de relance de
  5 s (A), 30 s (B) et 60 s (C) : la marge de 120 s du gardien (30 s + 60 s + 30 s) les couvre, et en B
  la restauration tombe quand même à 180,8 s.
- **En B, le processus figé ne survit pas** : sur cette build (26300), le SCM termine le processus
  qui n'a pas appelé `StartServiceCtrlDispatcher` au bout de 30 s. Le gardien n'a donc rien eu à
  terminer (`kill_processes_of` rend 0, aucune ligne dans `agent-recovery.log`). La procédure
  attendait un processus « qui peut rester vivant » et la ligne « processus du binaire remplacé
  terminé » ; le message réel, s'il y a lieu, est « processus du nouvel agent terminés »
  (`crates/agent-windows-host/src/recovery.rs:39-42`). La terminaison par le gardien n'a donc **pas
  été exercée** sur Windows réel.
- Aucun événement 7036 (changement d'état) n'est journalisé pour ces services sur cette build.

### Défauts trouvés

1. **Serveur : succès déclaré pendant la période d'essai** (**corrigé** par `355a3eb`, à rejouer
   sur VM : voir plus bas). Le candidat lancé en mode `run`
   se connecte avec la version `V` : la machine passe en `agent_version = V`, le planificateur clôt la
   cible en `succeeded` et la campagne en `completed` **~10 s après l'envoi** (`finished_at` de cet
   instant), alors que la bascule n'est pas encore jugée. Le `rolled_back` rapporté ~3 min plus tard
   réécrit bien la cible, mais la campagne reste `completed` : le seuil d'arrêt automatique n'a pas pu
   jouer, et dans un déploiement par lots, le lot suivant peut partir sur un faux succès. Si l'ancien
   agent ne rapporte rien (journal effacé, cas « journal altéré »), le faux succès est **définitif**.
   Cause probable : `close_campaign_targets`
   (`crates/server-core/src/repo/agent_updates.rs:1103-1121`) juge sur `m.agent_version = c.version`,
   que la connexion du candidat en essai suffit à remplir (le commentaire
   `agent_updates.rs:1406-1407` le prévoit pour la réécriture, pas pour la clôture de la campagne).
   Constaté sur les dix campagnes, aarch64 et x86_64.
   **Correctif** (`355a3eb`, [ADR 0007](../adr/0007-auto-mise-a-jour.md), « Succès côté serveur ») :
   le candidat en essai annonce `on_probation` dans sa poignée de main ; la passerelle ne tient
   alors pas sa version pour installée, et le succès n'est constaté qu'à la connexion de l'agent
   relancé par le SCM après la bascule. Un échec rapporté sur une campagne déjà `completed` fait
   jouer le seuil (campagne `stopped`, cause « … échec rapporté tardivement »). **À rejouer** avec
   une version N et une version de recette construites après `355a3eb` : cas A ou B → la cible
   reste `sent`/`verified` et la campagne `running` pendant l'essai et la surveillance du
   gardien, puis cible `rolled_back` et campagne `stopped` ; cas C → `succeeded` seulement après
   la connexion de `rmm-agent-<version>.exe` lancé par le SCM. Limite : une version de recette
   antérieure au correctif n'annonce pas son essai (ancien comportement, rattrapé seulement par le
   retour arrière tardif).
2. **Agent Windows : `uninstall` depuis le binaire installé, puis réinstallation → binaire réinstallé
   supprimé au redémarrage** (**corrigé** par `2062532` et `d9066ba`, **vérifié sur VM** le 2026-11-28,
   voir ci-dessous ; aggrave le défaut « `uninstall` lancé depuis le binaire installé
   laisse ce binaire » du lot 0). `uninstall` programme la suppression de `rmm-agent.exe` et du
   dossier (`PendingFileRenameOperations`) ; `install` recopie le binaire au même chemin **sans
   annuler** cette suppression. Joué : réinstallation à 12:43:55, redémarrage propre à 12:44 →
   `C:\Program Files\rmm` absent, 7000 « Le fichier spécifié est introuvable » (12:44:25), agent hors
   ligne jusqu'à une nouvelle installation. Cause : `delete_at_reboot`
   (`crates/agent-windows/src/install/native.rs:186-200`) sans contrepartie dans l'installation. La
   procédure de ce document (§ 8, désinstallation pendant la surveillance) y conduit : lancer
   `uninstall` depuis une copie hors de `C:\Program Files\rmm` l'évite.

   **Correctif** : `install` retire de `PendingFileRenameOperations` (et `…2`) les seules suppressions
   qui visent `C:\Program Files\rmm` ou son contenu, avant de recopier le binaire
   (`crates/agent-windows/src/install/pending_renames.rs`, `docs/exploitation/binaires-agent.md` § 5).
   Le premier correctif (`2062532`) ne reconnaissait pas le marqueur `*1` que Windows 11 (build
   26300) écrit devant chaque source (`*1\??\C:\Program Files\rmm\rmm-agent.exe`) : sur la VM, la
   réinstallation laissait les entrées en place ; `d9066ba` l'ignore à la comparaison.
   **Vérification** (VM Windows 11 ARM64, build 26300, binaire aarch64 livré par `agent-windows` sur
   `main` `d9066ba`, run `r_0hozqjhk87hp05ms`, sha256 `1d82ef14…c59cf596`, identité gardée) :
   suppression différée d'un fichier témoin hors du dossier (`foreign.tmp`, entrée « autre
   logiciel ») ; `uninstall` depuis `C:\Program Files\rmm\rmm-agent.exe` → valeur
   `[*1\??\…\foreign.tmp, '', *1\??\C:\Program Files\rmm\rmm-agent.exe, '', *1\??\C:\Program Files\rmm, '']` ;
   réinstallation → journal « suppression différée laissée par une désinstallation : annulée » pour les
   deux entrées rmm, valeur `[*1\??\…\foreign.tmp, '']` ; redémarrage propre (`shutdown /r /t 0`) →
   `foreign.tmp` supprimé (l'entrée gardée a bien joué), `C:\Program Files\rmm\rmm-agent.exe` présent
   (même empreinte), service `RUNNING`, aucun 7000, valeur absente, machine `online` dans la console
   4 s après le démarrage. Le même binaire a aussi nettoyé, à sa première installation, les entrées
   laissées plus tôt par `2062532` (poste « réparé »).

### Écarts avec la procédure

- Campagne : la cible passe par `succeeded` pendant ~3 min avant `rolled_back` (défaut n° 1) ; la
  campagne finit `completed` avec `rolled_back: 1`, jamais à l'état `rolled_back`.
- Cas B : processus figé terminé par le SCM, pas par le gardien (voir plus haut).
- Cas C : le gardien reste `RUNNING` jusqu'à la relance par le SCM (5, 30 ou 60 s selon le compteur
  d'échecs), pas « quelques secondes ».
- `recover --purge` : le refus est « option : sans objet pour « recover » » suivi de l'usage (code 2).
- Le refus de `recover` à la main affiche l'erreur brute de Windows (« IO error in winapi call »)
  avant « réservé au gestionnaire de services », et l'écrit aussi dans `agent-recovery.log`.

### Non joué

- x86_64 : désinstallation pendant la surveillance et journal altéré (mécanisme indépendant de
  l'architecture, joué en aarch64).
- Machine x86_64 **réelle** : toute la recette reste à rejouer (l'émulation x64 sur ARM ne la
  remplace pas).

État final de la VM : agent N aarch64 (`1ae64384…`) installé, service `RUNNING`, machine `online` en
`0.1.0` / `aarch64` dans la console, pas de valeur `Environment`, gardien absent (1060), ni
`update.json` ni suppression différée en attente.
