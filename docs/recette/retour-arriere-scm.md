# Recette — retour arrière garanti quand le binaire neuf échoue sous le SCM (Windows)

- **Statut** : **jouée le 2026-11-28** sur la VM ARM64, en aarch64 et en x86_64 émulé (voir « Résultats ») :
  les quatre cas passent sur les deux architectures ; **deux défauts** et des écarts de la procédure
  consignés, tous deux corrigés et **vérifiés sur VM** (le n° 1 par une 2e passe après `355a3eb`).
  Une **3e passe** après `57a189f` a exécuté le code SCM natif du désarmement d'un gardien resté
  d'une mise à jour précédente (faux gardien arrêté, démarré, bloqué au démarrage, au-delà du délai) :
  désarmé avant l'armement, ou bascule refusée proprement. Reste à rejouer sur une machine x86_64
  réelle.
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
   - cible : `sent` → `downloading` → `verified` ; pendant l'essai, `rmm-agent-$V.exe run
     --config …` tourne et écrit `logs\agent-probation.log` (connexion réussie, `on_probation: true`
     dans le journal de `rmm-server`) ; la cible **reste `verified`**, la campagne `running` et
     `agent_version` = N pendant l'essai et toute la surveillance du gardien (jamais `succeeded`) ;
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
   - l'ancien agent redémarré rapporte le retour : cible `rolled_back`, cause « le nouvel agent n'a
     pas confirmé sa connexion après la bascule », campagne `stopped` (« seuil d'échecs dépassé ») ; `GET /api/v1/machines/$M` : `agent_version` = N ;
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
- cible `rolled_back`, campagne `stopped`, gardien désenregistré, répertoire propre, comme au cas A.

## 6. Cas C — mise à jour réussie : le gardien disparaît

Sans variable `Environment`, lancer une campagne vers `V` (le binaire de recette démarre
normalement sans la variable). **Attendu** : bascule, gardien `RUNNING` pendant quelques
secondes, puis, à la première connexion du nouvel agent (`on_probation: false`) : cible `succeeded`
et campagne `completed` au passage suivant du planificateur (≤ 10 s), jamais avant, `sc.exe qc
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
- **Gardien resté d'une mise à jour précédente** (correctif `57a189f`) : **après** l'installation de
  N (`install` et `uninstall` désarment tout gardien), enregistrer à la main un faux
  `rmm-agent-recovery` (`sc.exe create rmm-agent-recovery binPath= "\"C:\Program Files\rmm\rmm-agent.exe\" recover" start= auto obj= LocalSystem`,
  invite `cmd` administrateur ; depuis PowerShell 5.1, écrire l'argument `'\"<chemin>\" recover'`), le
  laisser arrêté, puis lancer un cas A → `agent.log` montre « gardien du retour arrière désarmé »
  **avant** « gardien du retour arrière enregistré » (7045 sous le nom « Agent RMM (retour
  arrière) »), puis le cas A se déroule normalement. Pour un faux gardien **non arrêté** :
  `binPath= "C:\Windows\System32\PING.EXE -n 600 127.0.0.1"`, `sc start` juste avant la campagne
  (il reste `START_PENDING` jusqu'à l'abandon du SCM, 30 s) → bascule retardée jusqu'à cet abandon ;
  avec `ServicesPipeTimeout` (`HKLM\SYSTEM\CurrentControlSet\Control`) porté à 120000 et un
  redémarrage, il dépasse le délai de 30 s → cible `rejected`, « le service rmm-agent-recovery ne
  s'est pas arrêté dans le délai », service principal inchangé (retirer ensuite la valeur, supprimer
  le faux service et redémarrer). Résultats : « 3e passe ».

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

1. **Serveur : succès déclaré pendant la période d'essai** (**corrigé** par `355a3eb`, **vérifié sur
   VM** le 2026-11-28 : voir « 2e passe »). Le candidat lancé en mode `run`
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
   jouer le seuil (campagne `stopped`, cause « … échec rapporté tardivement »). **Vérification**
   (2e passe, serveur, N et `V` construits sur `main` `6d4445d`) : en A et B (aarch64) et en A
   (x86_64 émulé), la cible reste `verified`, la campagne `running` et `agent_version` = N pendant
   l'essai et les 180 s du gardien, puis cible `rolled_back` et campagne `stopped` (« seuil
   d'échecs dépassé ») à la seconde du rapport de l'ancien agent ; en C, `succeeded` seulement
   9 s après la connexion de `rmm-agent-<version>.exe` relancé par le SCM (70 s après l'envoi en
   aarch64, 40 s en x86_64, contre ~10 s avant le correctif). Limite : une version de recette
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

- Campagne (1re passe) : la cible passe par `succeeded` pendant ~3 min avant `rolled_back` (défaut
  n° 1) ; la campagne finit `completed` avec `rolled_back: 1`, jamais à l'état `rolled_back`. Depuis
  `355a3eb` (2e passe) : cible `verified` jusqu'au retour arrière, campagne `stopped` par le seuil.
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

### 2e passe (après `355a3eb`) : succès côté serveur seulement après la bascule

Objet : vérifier sur la VM le correctif du **défaut n° 1** (« Succès côté serveur », ADR 0007) avec un
serveur, une version N et une version de recette qui le contiennent tous.

- **Date** : 2026-11-28, de 16:51 à 17:15 (heure locale de la VM, UTC+1). Même poste, même machine
  `53a2aaad-b020-41eb-961c-ed2c01d2498a` (identité gardée à chaque réinstallation).
- **Constructions** (Sève, `workflow_dispatch` sur `main` `6d4445d`, descendant de `355a3eb`) : images
  `r_aqylffgjg7snor0s`, agent livré `r_8q2gh1wmeca4ibyy`, agent de recette `r_d7mgf072lmyzbcgl`
  (~15 min, sans file d'attente).
- **Serveur** : pile `deploy/compose` locale passée de `rmm-*:dcb2aa61eb9a` à `rmm-*:6d4445d39ac2`
  (`docker compose up -d` sur le volume existant). Ce redémarrage a joué pour la première fois sur un
  vrai volume le **déplacement des tables Better Auth vers le schéma `auth`** : `console-migrate` a
  journalisé « table … déplacée de rmm vers auth » pour 11 tables (`account`, `billingEvent`,
  `invitation`, `jwks`, `member`, `organization`, `session`, `subscription`, `twoFactor`, `user`,
  `verification`), puis « schéma auth, 0 table(s) créée(s), 0 table(s) complétée(s), 11 table(s)
  déplacée(s) », code 0. Nombre de lignes identique avant et après (`user` 4, `session` 20,
  `account` 4, `jwks` 1, `organization` 2, `member` 6, `verification` 0) ; schéma `rmm` : 33 → 22
  tables. Console en 200, `./api.sh login` → 200 (sessions existantes conservées), API de
  `rmm-server` joignable avec le JWT signé par la clé `jwks` déplacée.
- **Version N** : `0.1.0`, run `r_8q2gh1wmeca4ibyy`, sha256 aarch64 `d7d8ed55…fba43114`, x86_64
  `de9757a6…c5c64626` (manifeste et recalcul identiques). Sa poignée de main hors essai :
  `on_probation: false` (journal de `rmm-server`, « session d'agent établie »).
- **Version de recette `V`** : `0.1.1-recette.20261128153934`, run `r_d7mgf072lmyzbcgl`, sha256 aarch64
  `2c22f214…9e3f9a1`, x86_64 `24b85e9b…8d30a200`, identiques à l'empreinte calculée par le serveur à la
  publication (releases `12cc5aa5…` et `1f96b063…`, **retirées** après la recette).
- **Mesures** : instants serveur = journal de `rmm-server` (UTC) ; instants agent = `agent*.log` (UTC) ;
  relevés toutes les ~3 s de la campagne (`GET /api/v1/agent-update-campaigns/<id>` : statut, cible,
  `current_version`), de la machine (`GET /api/v1/machines/$M` : `status`, `agent_version`) et de la VM
  (`obs.ps1`). « Envoi » = « mise à jour d'agent envoyée » (passage du planificateur suivant la
  création de la campagne).

| Cas | Campagne | Chronologie (UTC) | Résultat |
|---|---|---|---|
| A aarch64 (`exit`) | `f646e960` | envoi 15:51:50.80 ; `verified` 15:51:51.07 ; session d'essai `on_probation: true` 15:51:51.68 → 15:51:51.84 ; bascule 15:51:52.04 ; `V` lancé par le SCM et sorti 15:51:57.10 (7000 + 7009, aucun 7031) ; **de 15:52:00 à 15:54:42 : cible `verified`, campagne `running`, machine `offline`, `agent_version` = 0.1.0** (45 relevés, puis deux relevés manqués, voir plus bas) ; restauration par le gardien 15:54:52.93 (**180,9 s**) ; ancien agent connecté 15:54:53.07 ; `RolledBack` 15:54:53.08 ; campagne **`stopped`** 15:54:53.09, « seuil d'échecs dépassé : 1 échec(s) sur 1 machine(s) terminée(s) (seuil 20 %) » | **OK** : jamais `succeeded` ; cible `rolled_back` (« le nouvel agent n'a pas confirmé sa connexion après la bascule »), `agent_version` = 0.1.0, gardien 1060, `update.json` absent, `rmm-agent.exe` seul |
| B aarch64 (`hang`) | `8a8d8bb4` | envoi 15:59:10.88 ; `verified` 15:59:11.15 ; essai `on_probation: true` 15:59:11.83 ; bascule 15:59:12.20 ; `V` lancé par le SCM 15:59:42.27 (30 s, 2ᵉ échec du compteur), « attente sans fin » ; `START_PENDING` de 15:59:44 à 16:00:11, 7000 + 7009 (30000 ms) à 16:00:12, processus `V` disparu à 16:00:14 (terminé par le SCM, comme en 1re passe) ; **de 15:59:11 à 16:02:10 : cible `verified`, campagne `running`, `agent_version` = 0.1.0** (68 relevés) ; restauration 16:02:12.96 (**180,8 s**) ; `RolledBack` 16:02:13.09 ; campagne **`stopped`** 16:02:13.10 (même cause) | **OK**, mêmes constats qu'en A |
| C aarch64 (succès) | `7ef2915a` | envoi 16:04:40.93 ; `verified` 16:04:41.19 ; essai `on_probation: true` 16:04:41.33 → 16:04:41.50 ; bascule 16:04:41.71 ; **de 16:04:42 à 16:05:41 : cible `verified`, campagne `running`, `agent_version` = 0.1.0** ; `V` lancé par le SCM 16:05:41.73 (60 s, 3ᵉ échec du compteur) et connecté **`on_probation: false`** à 16:05:41.79 ; gardien arrêté 16:05:41.76, désenregistré 16:05:42.26, « mise à jour confirmée » 16:05:42.27 ; `agent_version` = `V` relevée dès 16:05:44 (cible encore `verified`) ; **`succeeded` et campagne `completed` à 16:05:50.94** (passage suivant du planificateur) | **OK** : succès **70,0 s après l'envoi**, 69,2 s après la bascule, **9,1 s après la connexion de `rmm-agent-V.exe` relancé par le SCM** (avant le correctif : ~10 s après l'envoi, pendant l'essai) ; `rmm-agent-V.exe` seul, `qfailure` intact |
| A x86_64 émulé (`exit`) | `c6348914` | envoi 16:07:50.96 ; `verified` 16:07:51.25 ; essai démarré 16:08:00.05 (8,8 s après la vérification, sans doute le premier lancement de ce binaire x64 sous émulation : 0,3 s en C x86_64 ; cause non vérifiée), session `on_probation: true` 16:08:00.20 ; bascule 16:08:00.53 ; `V` sorti 16:08:05.58 (7000 + 7009) ; **cible `verified`, campagne `running`, `agent_version` = 0.1.0 de 16:07:53 à 16:11:00** (71 relevés) ; restauration 16:11:01.38 (**180,8 s**) ; `RolledBack` 16:11:01.54 ; campagne **`stopped`** 16:11:01.55 | **OK** |
| C x86_64 émulé (succès) | `ce661e6d` | envoi 16:13:11.03 ; essai `on_probation: true` 16:13:11.60 ; bascule 16:13:11.94 ; `V` relancé par le SCM à 30 s et connecté `on_probation: false` 16:13:42.20 ; gardien désenregistré 16:13:42.67 ; **`succeeded` / `completed` 16:13:51.04** | **OK** : 40,0 s après l'envoi, 39,1 s après la bascule, 8,8 s après la connexion du service relancé |

Constats :

- **Défaut n° 1 corrigé sur VM.** Sur les cinq campagnes, la cible n'est jamais passée par
  `succeeded` avant la connexion d'un agent hors essai, et `machines.agent_version` est restée la
  version installée pendant tout l'essai et toute la surveillance du gardien. Sur un retour arrière,
  la campagne passe `stopped` par le seuil d'arrêt (et non `completed` avec `rolled_back: 1` comme en
  1re passe) : un lot suivant ne partirait pas.
- La session d'essai dure 90 à 170 ms (connexion, témoin, fin) : la machine apparaît `online` puis
  `offline` pendant la surveillance du gardien, ce qui est exact (aucun agent connecté).
- Le délai entre la connexion de l'agent relancé et `succeeded` (8,8 à 9,1 s) est celui du passage du
  planificateur (`tick_secs` = 10) : la cible reste `verified` alors que `agent_version` vaut déjà `V`.
- Le compteur des actions de récupération du SCM s'accumule comme en 1re passe : relance de `V` à
  5 s (A), 30 s (B), 60 s (C) en aarch64 ; remis à zéro par la réinstallation de N x86_64 (5 s en A,
  30 s en C).
- Relevé : `tools/recette/api.sh` demande un jeton à `/api/auth/token` à chaque appel ; à deux appels
  toutes les ~3 s, le limiteur de Better Auth répond **429** (relevés manqués en A, à 15:54:46 et
  15:54:50 ; le journal de `rmm-server` couvre l'intervalle). Le relevé a ensuite réutilisé un même
  jeton. En A aussi, les relevés serveur de 15:51:44 à 15:51:56 (essai compris) sont perdus par une
  erreur du script de relevé ; le journal de `rmm-server` et `updated_at` de la cible (resté à
  15:51:51.07, passage à `verified`, jusqu'au retour arrière) montrent qu'elle n'a pas changé d'état entre-temps. Une interrogation toutes les 10 s (§ 3) n'est pas concernée.
- Non joué dans cette passe : B en x86_64, D, désinstallation pendant la surveillance, journal altéré
  (inchangés côté agent ; le cas « journal altéré » aboutirait désormais à `failed` au bout de
  `lost_after`, ADR 0007, non vérifié sur VM).

État final de la VM (17:15) : agent N aarch64 (`d7d8ed55…`) réinstallé, service `RUNNING`, machine
`online` en `0.1.0` / `aarch64` dans la console, pas de valeur `Environment`, gardien absent (1060),
ni `update.json` ni suppression différée en attente ; versions `V` retirées (`retired_at`
16:15:07Z).

### 3e passe (après `57a189f`) : désarmement d'un gardien resté d'une mise à jour précédente

Objet : exécuter pour la première fois sur Windows le code SCM natif du correctif `57a189f`
(« tout gardien resté d'une mise à jour précédente est désarmé avant d'armer le nouveau », ADR 0007,
« Armement » et « Fin ») : `clear_recovery` (arrêt, suppression, attente de la disparition du service),
`arm_recovery` en création seule, `start_recovery` qui refuse 1056, `forget_recovery(me)` qui ne
supprime que son propre service ; vérifier en même temps que les cas A et C n'ont pas régressé.

- **Date** : 2026-11-28, de 19:04 à 19:30 (heure locale de la VM, UTC+1). Même poste, même machine
  `53a2aaad-b020-41eb-961c-ed2c01d2498a` (identité gardée à chaque réinstallation).
- **Constructions** (Sève, `workflow_dispatch` sur `main` `0fc9f65`, descendant de `57a189f`) : agent
  livré `r_r3ahcl8ghbeucgdm`, agent de recette `r_u8c4gd6wakzeahiq` (~15 min chacun, en parallèle).
- **Serveur** : pile `deploy/compose` locale inchangée depuis la 2e passe (`rmm-*:6d4445d39ac2`,
  contient `355a3eb`).
- **Version N** : `0.1.0`, sha256 aarch64 `da429b1f…cfcc7cec`, x86_64 `dc489d15…c7a5b2d8` (manifeste
  et recalcul identiques).
- **Version de recette `V`** : `0.1.1-recette.20261128175710`, sha256 aarch64 `765d17b1…01856e31`,
  x86_64 `61752f88…5b663256`, identiques à l'empreinte calculée par le serveur à la publication
  (releases `79c365cf…` et `6fb7e60e…`, **retirées** après la recette, `retired_at` 18:29:19Z).
- **Mesures** : comme en 2e passe (journal de `rmm-server` et `agent*.log` en UTC, relevés toutes les
  ~5 s de la campagne, de la machine et de `obs.ps1`) ; pour le faux gardien, relevé de son état
  toutes les 0,5 s sur la VM. Le relevé serveur réutilise un même jeton (renouvelé sur 401) : aucun
  429 dans cette passe.
- **Faux gardien** : le scénario de la revue (gardien d'une confirmation précédente qui ne s'est pas
  laissé désarmer) ne se provoque pas sans modifier le code. Il est simulé en enregistrant à la main
  un service `rmm-agent-recovery` **après** l'installation de l'agent (`install` et `uninstall`
  désarment tout gardien, et l'agent le fait aussi à son démarrage sans journal) :
  `sc.exe create rmm-agent-recovery binPath= "\"<binaire>\" recover" start= auto obj= LocalSystem`
  (`rec\fake.ps1`), puis, selon le cas, démarré ou non.

| Cas | Campagne | Préparation | Chronologie (UTC sauf mention) | Résultat |
|---|---|---|---|---|
| A aarch64 (`exit`) | `4868d4b0` | N installé, aucun gardien (1060) | envoi 18:06:42.47 ; essai 18:06:51.26 (`on_probation: true`) ; gardien **enregistré** 18:06:51.68 (7045), **aucune ligne de désarmement** ; bascule 18:06:51.70 ; `V` lancé par le SCM et sorti 18:06:56.95 (7000 + 7009, seul 7031 : celui de l'ancien agent) ; cible `verified`, campagne `running`, `agent_version` = 0.1.0 de 18:06:46 à 18:09:47 (40 relevés) ; restauration 18:09:52.53 (**180,8 s**) ; ancien agent connecté 18:09:52.66 ; `rolled_back` 18:09:52.66 ; campagne **`stopped`** 18:09:52.67 (seuil) | **OK**, identique à la 2e passe ; gardien 1060, `update.json` absent, `rmm-agent.exe` seul |
| C aarch64 (succès) | `76ef822e` | sans `Environment` | envoi 18:11:02.47 ; essai 18:11:08.68 ; enregistré 18:11:09.11 ; bascule 18:11:09.15 ; `V` relancé par le SCM à 30 s (2ᵉ échec du compteur) et connecté `on_probation: false` 18:11:39.23 ; gardien arrêté (`Interrupted`) 18:11:39.23 ; **« gardien du retour arrière désarmé » 18:11:39.74** puis « mise à jour confirmée » 18:11:39.74 ; **`succeeded` / `completed` 18:11:42.49** | **OK** : succès 40,0 s après l'envoi, 3,3 s après la connexion du service relancé ; `rmm-agent-V.exe` seul (ancien supprimé après la disparition du gardien), `qfailure` intact |
| 4a — faux gardien **démarré**, machine en `V` | — | après C : faux gardien `"C:\Program Files\rmm\rmm-agent-V.exe" recover`, démarré (`sc start` → `RUNNING`, PID 1656) à 18:12:17 | `agent-recovery.log` 18:12:17.643 : « surveillance du nouvel agent », « aucune bascule en cours, rien à faire », `end=NothingToDo` ; service **disparu (1060) au premier relevé**, 0,7 s après ; aucun 7031/7034 ; agent `V` intact | **OK** : faits — `NothingToDo` à 18:12:17.643, service 1060 au relevé suivant, aucun 7031/7034, agent `V` intact ; la branche `Deleted` de `forget_recovery(me)` ne journalise rien : le gardien sans journal finit aussitôt et a supprimé son propre service (aucun autre acteur ne l'a fait). Un gardien démarré sans bascule en cours ne reste donc pas : il ne peut pas être « resté vivant » au moment d'une nouvelle bascule dans ce scénario |
| 4b — faux gardien **arrêté**, puis A | `f47c6b37` | N réinstallé (1060), puis faux gardien `"C:\Program Files\rmm\rmm-agent.exe" recover`, `AUTO_START`, `LocalSystem`, `STOPPED` (7045 « rmm-agent-recovery » à 18:12:49) ; `exit` | envoi 18:12:52.50 ; essai 18:12:53.43 ; **« gardien du retour arrière désarmé » 18:12:53.846**, « enregistré » 18:12:53.847, **7045 « Agent RMM (retour arrière) »** (notre nom d'affichage : service **créé**, pas reconfiguré) ; bascule 18:12:53.87 ; `V` sorti 18:12:59.11 (7000 + 7009) ; cible `verified` jusqu'au retour arrière (38 relevés) ; restauration 18:15:54.69 (**180,8 s**) ; `rolled_back` 18:15:54.80 ; campagne `stopped` | **OK** : gardien resté désarmé (0,4 s) **avant** l'armement ; le gardien qui surveille est bien celui de la nouvelle bascule et restaure ; nettoyage complet |
| 4c — faux gardien à image étrangère, puis C | `43bcdd79` | faux gardien `powershell.exe -NoProfile -Command Start-Sleep 600` démarré juste avant la campagne ; **le SCM l'a déclaré en échec aussitôt** (7000 + 7009 à la même seconde, `STOPPED`), cause non étudiée | envoi 18:16:32.55 ; essai 18:16:32.86 ; « désarmé » 18:16:33.272, « enregistré » 18:16:33.273 ; bascule 18:16:33.30 ; `V` relancé à 30 s, connecté 18:17:03.39 ; gardien `Interrupted` 18:17:03.39, « désarmé » 18:17:03.90 ; `succeeded` 18:17:12.56 | **OK** : un service `rmm-agent-recovery` étranger à l'agent (arrêté) est désarmé de même ; mais ce n'est pas le gardien « non arrêté » visé (voir 4d) |
| 4d — faux gardien **non arrêté** (`START_PENDING`), puis A | `bc99e8a3` | N réinstallé ; faux gardien `PING.EXE -n 600 127.0.0.1`, démarré à 18:18:11 : reste `START_PENDING` (n'appelle jamais `StartServiceCtrlDispatcher`, n'accepte pas l'arrêt) jusqu'à l'abandon du SCM à 30 s ; `exit` | envoi 18:18:12.58 ; essai 18:18:12.87, candidat terminé vers 18:18:13.3 ; **bascule en attente** : le faux gardien reste `START_PENDING` ; le SCM l'abandonne à 18:18:40 (7009 + 7000) ; **« désarmé » 18:18:40.961** (~27,6 s d'attente), « enregistré » 18:18:40.962 (7045), bascule 18:18:40.98 ; `V` sorti 18:18:46.03 ; cible `verified` jusqu'au retour arrière (45 relevés) ; restauration 18:21:41.87 (**180,9 s**) ; `rolled_back` 18:21:42.03 ; campagne `stopped` | **OK** : `clear_recovery` a demandé l'arrêt, **attendu l'arrêt effectif**, supprimé le service et attendu sa disparition avant d'armer ; la bascule est seulement retardée, jamais faite à côté d'un gardien vivant |
| 4e — faux gardien non arrêté **au-delà du délai**, puis C | `3eb90265` | `ServicesPipeTimeout` = 120000 et redémarrage (le faux gardien reste ainsi `START_PENDING` 120 s, plus que les 30 s de `clear_recovery`) ; même faux gardien `PING.EXE`, démarré à 18:22:56 ; sans `Environment` | envoi 18:23:02.63 ; essai 18:23:03.14 ; journal `committed`, **service principal jamais changé** (`rmm-agent.exe` à chaque relevé), aucun gardien créé (pas de 7045) ; **18:23:33.73 « bascule impossible : l'ancien agent reste », raison « le service rmm-agent-recovery ne s'est pas arrêté dans le délai »** (≈ 30 s) ; abandon : nouvel essai de désarmement au mieux, 30 s, puis 18:24:03.89 « gardien du retour arrière non désenregistré » (avertissement) ; candidat supprimé, `update.json` effacé ; agent reconnecté 18:24:03.91 ; cible **`rejected`** (même raison) 18:24:04.23 ; campagne `stopped` (seuil) | **OK** : **renonciation propre**, aucune bascule sans gardien ; l'ancien agent reste en service. Le faux gardien reste enregistré (il ne s'est pas laissé arrêter) |
| A x86_64 émulé (`exit`) | `51d26394` | N x86_64 installé (compteur du SCM remis à zéro) | envoi 18:25:42.64 ; essai 18:25:43.00 ; enregistré 18:25:43.41 (aucune ligne de désarmement) ; bascule 18:25:43.45 ; `V` sorti 18:25:48.51 (7000 + 7009) ; cible `verified` jusqu'au retour arrière (40 relevés) ; restauration 18:28:44.30 (**180,9 s**) ; `rolled_back` 18:28:45.16 ; campagne `stopped` | **OK**, identique à la 2e passe |

Constats :

- **Code SCM natif du correctif exécuté sur Windows**, sans erreur :
  - `clear_recovery` **sans gardien** (A aarch64 et x86_64) : sans effet et **silencieux** — rien n'est
    journalisé quand le service n'existe pas (`crates/agent-windows/src/service/native.rs:349`,
    `clear_recovery` : retour immédiat si `stop_and_delete` rend `false`) ; la preuve du no-op est la
    séquence inchangée (période d'essai → « enregistré » en 0,4 s → bascule), sans
    `RecoveryStillRegistered` ni `RecoveryDeleteTimeout` ;
  - `clear_recovery` **sur un gardien arrêté** (4b, 4c) : supprimé et disparu en moins de 0,5 s,
    « gardien du retour arrière désarmé » ;
  - `clear_recovery` **sur un service non arrêté** (4d) : arrêt attendu (27,6 s, jusqu'à l'abandon par
    le SCM), puis suppression et disparition, puis armement ;
  - `clear_recovery` **dont le délai est dépassé** (4e) : `StopTimeout`, bascule refusée, cible
    `rejected` ;
  - `clear_recovery` **sur le gardien en cours, à la confirmation** (C aarch64, 4c) : `finalize` passe
    désormais par lui (`update/native.rs`) ; le message de confirmation est devenu « gardien du retour
    arrière désarmé » (2e passe : « désenregistré ») ; arrêt (`Interrupted`), suppression et
    disparition en 0,5 s, puis suppression de l'ancien binaire ;
  - `arm_recovery` en **création seule**, chemin « création réussie » : 7045 à chaque armement, y
    compris après un faux gardien (4b, 4d : nom d'affichage « Agent RMM (retour arrière) », le faux
    portait le nom court) ;
  - `start_recovery`, chemin nominal : à chaque bascule (A, C, 4b, 4c, 4d, x86_64), gardien `RUNNING`
    au relevé suivant ;
  - `forget_recovery(me)`, branche **service propre** : en 4a (`NothingToDo`, service supprimé) et à
    chaque restauration (A, 4b, 4d, x86_64 : `Restored`, gardien 1060 ensuite).
- **Non exercé sur Windows** (non reproductible sans modifier le code) : `start_recovery` qui refuse
  1056 (`RecoveryAlreadyRunning`), `arm_recovery` qui refuse un service encore enregistré
  (`RecoveryStillRegistered` : `clear_recovery` le précède et réussit ou fait renoncer avant), et la
  branche `NotOwn` de `forget_recovery` (gardien périmé qui sort en erreur). Il faudrait qu'un gardien reste vivant **après** `clear_recovery`, ou qu'un gardien
  vivant voie son service réarmé sur un autre binaire : `clear_recovery` attend justement l'arrêt et
  la disparition (4d, 4e), et un gardien démarré sans bascule en cours se termine aussitôt (4a). Ces
  deux branches ne restent couvertes que par les tests unitaires (registre simulé,
  `recovery_is_own`).
- **Renonciation (4e) : l'agent reste hors ligne ~61 s** (18:23:02.70 → 18:24:03.91) : 30 s
  d'attente dans `commit`, puis 30 s de plus parce que l'abandon (`ImageSwitch::discard`,
  `crates/agent-windows/src/update/mod.rs:224-230`) rappelle `disarm_quietly` (`:199-203`), donc
  `clear_recovery`, sur le même service qui ne s'arrête pas. Sans conséquence sur la sûreté (la
  bascule n'a pas eu lieu, l'ancien agent reprend) ; c'est une attente en double, pas un défaut.
  Le gardien resté n'est pas retiré : l'agent réessaie à son prochain démarrage sans journal
  (`discard_stale`) et à la mise à jour suivante.
- Le délai entre la vérification du binaire et le début de l'essai varie de 0,1 s à 8,6 s (8,6 s en A
  aarch64, 5,9 s en C ; 0,1 à 0,9 s dans les autres cas) : en 2e passe, l'écart de 8,8 s observé en x86_64
  n'était donc pas propre à l'émulation. Cause non étudiée, sans effet sur la recette.
- Compteur du SCM : relance de `V` à 5 s (A), 30 s (C) ; remis à zéro par chaque réinstallation.
- Non joué dans cette passe : B, D, désinstallation pendant la surveillance, journal altéré (inchangés
  côté agent).

État final de la VM (19:30) : agent N aarch64 (`da429b1f…`) réinstallé, service `RUNNING`, machine
`online` en `0.1.0` / `aarch64` dans la console, pas de valeur `Environment`, gardien absent (1060),
aucun faux service, `ServicesPipeTimeout` retiré (valeur absente à l'origine) et VM redémarrée,
ni `update.json` ni suppression différée en attente ; versions `V` retirées.
