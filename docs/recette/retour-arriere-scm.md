# Recette — retour arrière garanti quand le binaire neuf échoue sous le SCM (Windows)

- **Statut** : procédure **à jouer** (rien n'est encore consigné ; remplir « Résultats » en la jouant)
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
pas, et l'image ne l'active que sur demande explicite (`--build-arg CARGO_FEATURES=recette`, qui
affiche « ATTENTION : features recette … » dans le journal de construction). Un binaire de recette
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
   `agent-windows` vert sur `main`) :
   ```bash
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
3. **Version N+1 de recette** : sur une copie de travail du même commit, monter `version` de
   `[workspace.package]` dans `Cargo.toml` (ex. `0.1.1-recette`, puis `0.1.2-recette`… une version par
   cas : le serveur refuse de republier une version), sans rien engager, puis :
   ```bash
   docker build -f build/agent-windows/Dockerfile --build-arg GIT_COMMIT=$(git rev-parse HEAD) \
     --build-arg CARGO_FEATURES=recette --output type=local,dest=dist-recette .
   ```
   Le journal affiche « ATTENTION : features recette ». Binaires :
   `dist-recette/aarch64-pc-windows-msvc/rmm-agent.exe` et `dist-recette/x86_64-pc-windows-msvc/rmm-agent.exe`.
4. Repères :
   ```bash
   export RMM_ENV_FILE=/chemin/vers/deploy/compose/.env RMM_INSECURE=1   # pile locale seulement
   ./api.sh login
   M=<id de la machine de la VM>            # ./api.sh GET /api/v1/machines
   A=aarch64                                # x86_64 pour le passage sous émulation
   ```

## 3. Publier et lancer une mise à jour de recette

Pour une version `V` (ex. `0.1.1-recette`) :

```bash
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
2. Publier `0.1.1-recette` et lancer la campagne (§3).
3. **Attendu, dans l'ordre :**
   - campagne : `sent` → `downloading` → `verified` ; pendant l'essai, `rmm-agent-0.1.1-recette.exe run
     --config …` tourne et écrit `logs\agent-probation.log` (connexion réussie) ;
   - **bascule** : `sc.exe qc rmm-agent` désigne `"C:\Program Files\rmm\rmm-agent-0.1.1-recette.exe" service` ;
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

Même déroulé avec `RMM_RECETTE_SCM=hang` et la version `0.1.2-recette`. **Attendu** en plus du cas A :

- après la bascule, `sc.exe query rmm-agent` reste `START_PENDING` environ 30 s, puis le SCM abandonne
  (événements 7009 « délai de 30000 ms » et 7000, erreur 1053) ; le processus
  `rmm-agent-0.1.2-recette.exe` peut **rester vivant** (`Get-Process rmm-agent*`) ;
- `"boots": 0` dans `update.json` ;
- vers 180 s : restauration par le gardien ; `agent-recovery.log` montre en plus « processus du
  binaire remplacé terminé » (le processus figé est terminé), puis le service repart sur
  `rmm-agent.exe` ; plus aucun processus `rmm-agent-0.1.2-recette.exe` ;
- campagne `rolled_back`, gardien désenregistré, répertoire propre, comme au cas A.

## 6. Cas C — mise à jour réussie : le gardien disparaît

Sans variable `Environment`, publier `0.1.3-recette` (binaire de recette, qui démarre normalement
sans la variable) et lancer la campagne. **Attendu** : bascule, gardien `RUNNING` pendant quelques
secondes, puis, à la première connexion du nouvel agent : campagne `succeeded`, `sc.exe qc
rmm-agent-recovery` → `FAILED 1060`, `update.json` absent, `C:\Program Files\rmm\` ne contient plus que
`rmm-agent-0.1.3-recette.exe` (l'ancien binaire, image du gardien, est supprimé **après** l'arrêt du
gardien). `sc.exe qfailure rmm-agent` : toujours RESTART 5000 / 30000 / 60000 (réécrites à la bascule).

Revenir ensuite à N (désinstaller, réinstaller N) avant les cas suivants : le gardien ne doit être
armé que par un ancien agent **livré**.

## 7. Cas D — coupure pendant la surveillance

Rejouer le cas A (version `0.1.4-recette`) et **couper la VM brutalement** environ 60 s après la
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

## Résultats (à remplir)

- **Date**, **commit de N**, **sha256 des binaires** (`manifest.json`), **architecture** (aarch64 /
  x86_64 émulé) :

| Cas | aarch64 | x86_64 (émulation) | Constats (événements SCM, délais mesurés) |
|---|---|---|---|
| A — plantage avant le SCM | | | |
| B — blocage, 1053 | | | |
| C — succès, gardien désenregistré | | | |
| D — coupure pendant la surveillance | | | |
| Désinstallation, `recover` à la main | | | |

Reporter ensuite l'état dans [`README.md`](README.md) et la section « Ce qui reste à prouver » de
l'ADR 0007.
