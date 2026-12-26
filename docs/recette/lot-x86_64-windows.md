# Recette de l'agent Windows sur une machine x86_64 réelle (KVM)

- **Date** : 2026-11-29
- **Poste** : VM KVM **Windows 11 Entreprise (évaluation) x64**, fr-FR, build **26300.9457**, sur
  l'hyperviseur Proxmox VE 9.2 `sd-148476` (AMD EPYC 7281, virtualisation matérielle, **pas
  d'émulation**) : 4 vCPU (`cpu: host`), 8 Go, q35 + OVMF Secure Boot + TPM 2.0, virtio-scsi et
  virtio-net ; installation sans surveillance depuis l'ISO d'évaluation officielle de Microsoft et les
  pilotes virtio-win 0.1.302 de Fedora. Aucune carte graphique : affichage virtuel `virtio-gpu`
  (1920×1080) pour les mesures, `qxl` à deux têtes pour l'essai multi-écrans. Session `rmmadmin`
  ouverte (ouverture automatique).
- **Serveur** : VM Debian 13 x86_64 (2 vCPU, 4 Go) sur le même pont privé NAT, pile de production
  `deploy/compose` (`docker-compose.yml`, sans la surcharge locale) avec les images amd64 du commit
  `d0ef518` (run `r_1ju51oer27bstcrc`, `rmm-*:d0ef5183ab0e`), `RMM_DOMAIN=x64.localhost`,
  `RMM_CONSOLE_URL=https://console.x64.localhost:9443`, amorçage par `console-admin` (§ 7 de
  `installation.md` : administrateur, organisation interne, technicien, groupe, jeton ; 6 éléments).
  Rien n'est exposé sur Internet : la console est jointe depuis le poste du développeur par un tunnel
  SSH, l'agent par `agents.x64.localhost` → serveur dans le fichier `hosts` du poste.
- **Agent** : `rmm-agent.exe` **x86_64**, non signé, run `r_ovswkpvcaejxrzg6` (`agent-windows.yml` sur
  `main` = `8c468c6` ; seule la documentation diffère de `d0ef518`), sha256 `ef97f182…5e26`, PE `0x8664`,
  version 0.1.0. Binaire de recette pour l'auto-mise à jour : run `r_88ardvg7bbqhff56`
  (`agent-windows-recette.yml`), version `0.1.1-recette.20261129114454`, sha256 `c2e36b3c…8281`.
- **Chemin de l'agent** : Caddy (SNI `agents.x64.localhost`, passage TCP) puis TLS épinglé vers `rmm-server`.
- **Clients** : [`tools/recette/`](../../tools/recette/README.md) (`api.sh` avec `RMM_PASSWORD_FILE`,
  `run.sh`, `term.mjs`, `deploy.sh`, `files.mjs`, et deux clients ajoutés pour cette recette :
  `desk-mesure.mjs` pour les mesures du bureau distant, `desk-actions.mjs` pour le piloter par une
  liste d'actions). Deux emplacements du client : **réseau local** (client lancé sur la VM serveur,
  même pont que le poste) et **à distance** (poste du développeur, Internet puis tunnel SSH ;
  aller-retour réseau de 30 à 40 ms).

> Ce que cette recette **ne** couvre **pas** : un PC physique avec carte graphique (encodeur H.264
> matériel), un vrai double écran, la visionneuse dans un **navigateur** (voir « Non vérifié »), un
> réseau d'entreprise réel. Toutes les mesures du bureau distant ont été prises par les clients de
> recette, qui reproduisent les messages de la console sans le décodage ni l'affichage du navigateur.

## Lots 0 et 1 — installation, enrôlement, inventaire, présence

| # | Critère (CDC §6.2, lot 0) | Résultat |
|---|---|---|
| 1 | `.exe` non signé installé en service `SYSTEM`, visible en < 30 s | **OK** — `install` (jeton lu dans un fichier, supprimé ensuite) : service `LocalSystem`, `AUTO_START`, relance 5/30/60 s ; enrôlé et connecté **2 s** après le lancement de `install`. Inventaire : `Windows 11 Enterprise Evaluation`, 26H2, build 26300.9457, **arch `x86_64`**, WORKGROUP, utilisateur connecté `RMM-X64-W11\rmmadmin`, capacités au complet (dont `desktop`, `files`, `self_update`) |
| 2 | Redémarrage du poste : reconnexion seule en < 60 s | **OK** — hors ligne 5 s après `Restart-Computer`, **en ligne 33 s** après l'ordre |
| 7 | Survie à la coupure brutale du serveur | **OK** — `kill -9` de `rmm-server` pendant 20 s ; session d'agent rétablie **0,55 s** après l'ouverture de l'écouteur agents |
| — | Coupure du réseau du poste (lien virtuel coupé 2 min) | **OK** — le serveur tient la session pour morte après 90 s de silence, l'agent aussi (`HeartbeatTimeout`), puis reconnexion 3 s après le rétablissement du lien |

Écrans de la console avec ces données : non vérifiés (voir « Non vérifié »).

## Lot 2 — commandes et terminal

| Vérification | Résultat |
|---|---|
| `Get-Process \| Select-Object -First 5`, `whoami`, accents, `exit 4`, en `SYSTEM` | **OK** — `autorite nt\système`, processus 64 bits (`AMD64`), « éàçù » intacts, code 4 restitué ; 5,2 s pour la première exécution (démarrage à froid de PowerShell), **2,4 s** ensuite |
| Contexte **`logged_on_user`** | **OK** — `rmm-x64-w11\rmmadmin`, session 1, code 0, 1,9 s (non vérifié jusqu'ici sur aucune VM) |
| Critère 3 : annulation d'un script qui a lancé `ping.exe -n 300` | **OK** — `ping` présent avant (1), **tué** après l'annulation (0), statut `cancelled` |
| Critère 2 : terminal ConPTY en `SYSTEM` (`term.mjs`) | **OK** — `whoami` en `SYSTEM`, largeur 100 colonnes, `Read-Host` avec réponse « Jean-Éloi » renvoyée intacte, `exit 7` restitué |
| Terminal en `logged_on_user` | **OK** — `rmm-x64-w11\rmmadmin`, `exit 7` |

## Lot 3 — journaux d'événements

| Vérification | Résultat |
|---|---|
| 50 derniers événements *System* | **OK** — 50 enregistrements en 0,52 s, messages formatés en français, curseur de page suivante |
| Filtre `error,warning` | **OK** — 28 enregistrements (18 avertissements, 10 erreurs), 0,32 s |
| Pagination | **OK** — page suivante au curseur rendu, enregistrements contigus |
| *Security* lisible en `SYSTEM` | **OK** — 0,29 s |
| Erreurs des dernières 24 h (critère 2, exigé < 5 s) | **OK** — 10 erreurs en **0,30 s** (aller-retour complet par l'API) |

## Lot 4 — bureau distant

### Mesures (critères 1 et 4)

Contenu « vidéo » plein écran sur le poste : fenêtre qui redessine en continu des bandes en
mouvement, 40 disques aléatoires et un chronomètre au centième (rendu logiciel GDI, environ 165 %
d'un cœur de la VM à lui seul). Client : `desk-mesure.mjs`, 120 s, déplacements de souris à 20 Hz
et un `ping` par seconde, qualité par défaut (plafond 4000 kbit/s, 30 img/s).

| Mesure (1920×1080, H.264 **logiciel**) | Réseau local | À distance (Internet + tunnel) |
|---|---|---|
| Encodeur annoncé | « H264 Encoder MFT », `hardware: false` (la VM n'a pas de GPU : pas d'encodeur matériel) | idem |
| Première image après l'ouverture | 0,1 à 0,5 s | 0,5 s |
| Cadence reçue | **20,9 img/s** (2669 images en 128 s) | 20,9 img/s |
| Débit | **2,8 Mbit/s** (stats de l'agent : moy. 2798 kbit/s, max 2933) | 2,8 Mbit/s |
| « Aller-retour » (`ping` → `pong`, ce qu'affiche la console) | médiane **6 ms**, p95 28 ms, max 45 ms | médiane 39 ms, p95 60 ms, max 153 ms |
| Latence entrée → image (méthode A sans décodage ni affichage) | médiane **29 ms**, p95 52 ms, max 117 ms (n = 2479) | médiane **65 ms**, p95 91 ms, max 452 ms (n = 2353) |
| CPU de la capture (stats de l'agent, % de la machine) | moy. **18,9 %** (max 22,5 %) | 19,2 % |
| Contrôle croisé sur le poste : processus `desktop-helper` | 82,9 % d'un cœur = **20,7 %** des 4 vCPU ; service `rmm-agent` < 1 % | — |
| CPU côté hôte pendant les 2 min (processus KVM) | VM Windows 217 % d'un cœur (165 % avec le seul contenu animé, sans session) ; VM serveur 10 % d'un cœur ; hôte (32 threads, toutes VM) 12 % occupé | — |

Critère 1 (latence perçue < 200 ms) : la méthode **A** donne 29 ms en réseau local et 65 ms à distance
(médianes), hors décodage et affichage par le navigateur. La méthode **B** (film au ralenti, « verre à
verre ») n'est pas faisable sur une VM sans écran physique : non mesurée.

**Second technicien** (critère 4) : un second compte (`tech@…`, rôle technicien) ouvre le bureau de la
même machine au bout de 65 s : session **rejointe** (`joined: true`, même `session_id`), mêmes images
(20,9 img/s), sa propre mesure d'aller-retour. CPU de l'assistant sur le poste : **19,8 % avec un
spectateur, 19,0 % avec deux** (écart < 10 %) ; un seul processus `desktop-helper`.

**Cadence avec l'affichage QXL** : avec l'adaptateur `qxl` (pilote `qxldod`, qui déclare une
fréquence de rafraîchissement de 1 Hz), l'agent ne produisait que **6 img/s**, quel que soit le contenu
(même une animation légère dessinée à 37 img/s), le chemin réseau ou le mode de capture (DXGI pour un
écran, GDI pour « tous les écrans »), avec une charge de capture faible (5 à 8 %). Avec `virtio-gpu`,
même poste, même agent : 21 img/s. C'est une limite de l'affichage virtuel, pas de l'agent : les
mesures ci-dessus sont prises avec `virtio-gpu`.

### Autres critères

| # | Vérification | Résultat |
|---|---|---|
| 2 | Poste derrière un NAT, aucun port entrant (`Get-NetTCPConnection` pendant une session) | **OK** — deux connexions **sortantes** de `rmm-agent.exe` vers `10.20.0.200:443` (contrôle et relais), **aucune** écoute |
| 3a | Invite **UAC** (`regedit` lancé sans élévation) | **OK** — l'invite (au premier plan après un clic sur la barre des tâches, depuis la visionneuse) est **capturée** et le clic sur « Oui » depuis la visionneuse est **injecté** : `regedit` démarre élevé (session 1). Bureau Winlogon suivi par l'assistant (journal), capture GDI en repli de DXGI (`DuplicateOutput` refusé sur le bureau sécurisé). Voir le défaut **X2** pour l'annonce à la console |
| 3b | Verrouillage puis Ctrl+Alt+Suppr | **OK en partie** — écran de verrouillage capturé, touche Espace injectée, puis **`secure_attention`** (Ctrl+Alt+Suppr par le service) : le champ de mot de passe de `rmmadmin` s'affiche, `desktop_changed: secure` annoncé. La saisie du mot de passe et la réouverture de session **n'ont pas été jouées** (règle de la recette : aucun mot de passe saisi par l'agent de recette) |
| 3c | Session fermée, groupe en `prompt` : ouverture sur l'**écran de connexion** | **OK en partie** — aucune question posée (personne n'est connecté), écran de connexion capturé et pilotable (Espace → champ de mot de passe). La connexion elle-même n'a pas été jouée (même raison) |
| 5 | Multi-écrans (affichage `qxl` à deux têtes, bureau étendu 2 × 1920×1080) | **OK en partie** — deux écrans annoncés (`screens`), écran 2 seul affiché sur demande (1920×1080), « tous les écrans » assemblés en **3840×1080** (capture GDI). Clics sur chaque écran **non vérifiés**. Pas de vrai double écran physique |
| 6 | Audit | **OK** — `desktop.open` (consentement, technicien), `desktop.join` par spectateur, `desktop.close` avec `duration_ms`, `opened_at`, `closed_at`, `viewers_total` et la cause (`consent_denied`, `consent_timeout`…) |
| 7 | Consentement selon le groupe | **OK** — `prompt` : boîte « Assistance à distance / Remote assistance » bilingue sur le poste, qui annonce le partage du presse-papiers ; **Non** → fin `consent_denied` en 7,6 s ; **silence** → `consent_timeout` à 20 s ; **Oui** → images. `notify` : message affiché, session ouverte sans attendre. `none` : rien d'affiché. Remarque : la boîte apparaît **sans le focus** (fenêtre inactive), l'utilisateur doit cliquer dessus (ou Alt+Tab) pour répondre au clavier |
| 8 | IP non listée, puis `X-Forwarded-For` forgé vers une IP listée | **OK** — liste de l'organisation réduite à `192.0.2.0/24` (`console-admin ip-allowlist`) : jambe spectateur refusée **`403 ip_not_allowed`** avant toute ouverture de WebSocket, dans les deux cas ; refus audité `operator_ip.denied` (source réelle) ; liste vidée ensuite |
| — | Presse-papiers (« automatique, annoncé ») | **OK** — console → poste : « envoyé depuis la console : àéîõü € ✓ » relu sur le poste, **identique** caractère par caractère (U+00E0…U+2713) ; poste → console : « copié sur le poste x64 : ÉÈ ü € » reçu tel quel (`clipboard`) |
| P3 | Cinq sessions simultanées | non joué (une seule machine) |

## Lot 5 — paquets et correctifs

| Essai | Résultat |
|---|---|
| **winget** Notepad++ (`Notepad++.Notepad++`) | **ÉCHEC** puis **OK avec contournement** — voir le défaut **X1** : `0x8A15005E`, la source `msstore` du winget livré avec cette image (App Installer 1.21) échoue sur son certificat et winget refuse de choisir. Avec `install_args: ["--source","winget"]` : installé (8.9.9.1, empreinte de l'installeur vérifiée par winget), 29 s du déploiement au résultat. **Corrigé** (`bbb8601`) et revérifié : voir [la revérification](#revérification-des-défauts-x1-et-x2) |
| **MSI** : agent invité QEMU (`qemu-ga-x86_64.msi`, tiré de l'ISO virtio-win) publié dans le dépôt du serveur | **OK** — empreinte rendue par le serveur identique à celle du fichier, `msiexec` code 0, service `QEMU-GA` démarré, 22 s du déploiement au résultat ; répertoire de travail de l'agent nettoyé |
| **Correctif Windows** : relevé des correctifs en attente (5, dont le cumulatif KB5132061), installation de **KB5007651** (plateforme Windows Security) par un déploiement `windows_updates` | **OK** — `HRESULT 0x00000000`, pas de redémarrage requis, 11 s d'installation. Le service `wuauserv` a été remis en `Manual` le temps de l'essai, puis désactivé de nouveau |

## Lot 6 — transfert de fichiers

Client `files.mjs` sur le réseau local, fichier aléatoire de **600 Mo** (629 145 600 octets, sha256
`3a5ac66d…776e`), `C:\Temp` du poste.

| Essai | Résultat |
|---|---|
| Envoi vers le poste, coupure du **lien réseau de la VM** pendant 27 s (`qm set … link_down=1`) | **OK** — transfert terminé dans la même tentative (63 s au total), **empreinte vérifiée** par l'agent ; la connexion TCP du relais a survécu à la coupure |
| Envoi, coupure du lien pendant **2 min** | **OK** — la session de contrôle de l'agent tombe et se rétablit (90 s de silence), mais la jambe du transfert survit elle aussi et le transfert se termine (169 s au total), empreinte vérifiée, `Get-FileHash` identique sur le poste. La reprise applicative n'a donc pas été provoquée par une vraie coupure réseau (voir la remarque ci-dessous) |
| Récupération avec coupure côté client après 300 Mo (`--cut`), puis **reprise** au décalage reçu | **OK** — 2 tentatives, 4,0 s + 4,5 s, **EMPREINTE OK** (sha256 du fichier reçu identique) |
| Envoi avec coupure côté client après 250 Mo, puis **reprise** au décalage annoncé par l'agent | **OK** — 3,6 s + 6,1 s, empreinte vérifiée |
| Débit (réseau local, VM à VM) | environ **70 Mo/s** en récupération, **60 Mo/s** en envoi |
| Suppression d'un dossier **non vide** (`C:\Temp`) | **refusée** — `failed`, code `not_empty` (« Le répertoire n'est pas vide. (os error 145) ») |
| Création puis suppression d'un dossier vide, suppression de fichiers | **OK** |
| Audit | `file.upload` / `file.download` avec chemin, taille, empreinte, `resume_from`, durée ; tentatives coupées en `failure`, reprises en `success` ; `file.delete` refusé en `failure` |

Remarque : pendant une coupure réseau du poste, la jambe du relais d'un transfert n'a pas de délai de
silence (contrairement à la session de contrôle, tenue pour morte après 90 s) : le transfert attend
le retour du réseau. C'est favorable ici ; une coupure définitive n'a pas été essayée (combien de temps
le spectateur attend-il ?).

## Auto-mise à jour

| Cas ([`binaires-agent.md`](../exploitation/binaires-agent.md#recette-sur-la-vm-windows)) | Résultat |
|---|---|
| 3 — mise à jour réussie, 0.1.0 → `0.1.1-recette.20261129114454` (publication `201`, sha256 identique au manifeste) | **OK** — `pending` → `verified` (4 s) → `succeeded`, campagne `completed` **14 s** après sa création ; service sur `rmm-agent-0.1.1-recette….exe`, seul fichier de `C:\Program Files\rmm\`, `update.json` absent, gardien `rmm-agent-recovery` absent (1060), machine en `agent_version` neuve |
| 4 — binaire corrompu (0.1.2 : fichier altéré d'un octet, même taille, dans le dépôt du serveur) | **OK** — `rejected` en 3 s, « empreinte SHA-256 différente de celle annoncée », service non arrêté, aucun nouveau fichier ; campagne **`stopped`** (« seuil d'échecs dépassé : 1 échec(s) sur 1 machine(s) terminée(s) (seuil 20 %) ») |
| 5 — nouvelle version qui plante au démarrage (copie de `whoami.exe` en 0.1.3) | **OK** — `rolled_back` en 10 s, « le nouvel agent s'est arrêté avant de se connecter (exit code: 1) », service resté sur l'ancien binaire, candidat supprimé, campagne `stopped` |
| 6 — nouvelle version qui ne se connecte jamais | **non joué** — aucun exécutable de Windows 11 26300 essayé ne reste en vie lancé en session 0 avec `run --config …` : `notepad.exe` (simple lanceur de l'application du Store), `charmap.exe`, `rundll32.exe` et `cmd.exe` sortent aussitôt en code 0, ce qui rejoue le cas 5 (`rolled_back`, « s'est arrêté avant de se connecter (exit code: 0) »). Il faut un exécutable de recette qui attend sans se connecter |
| 7 — coupure pendant l'essai | **non joué** (dépend du cas 6 : la période d'essai du vrai binaire dure quelques secondes) |
| 8 — rétrogradation (0.1.0 publiée, campagne vers 0.1.0 depuis la version de recette) | **OK** — acceptée, `succeeded` en 46 s, service sur `rmm-agent-0.1.0.exe` |

Les versions d'essai (0.1.1-recette à 0.1.7) ont été retirées du catalogue à la fin (`DELETE
/api/v1/agent-releases/{id}`) ; la machine tourne en 0.1.0 (binaire livré).

## Windows Server Core et Windows N (issue #44)

L'agent jusqu'à la v0.10.0 ne démarrait pas sur Windows Server 2022 Core (`install`, `--help` et
`--version` muets, code de sortie `-1073741515` = `0xC0000135`, `STATUS_DLL_NOT_FOUND`) : `sas.dll` et
`mfplat.dll` étaient importées statiquement. Depuis la v0.10.1, elles sont chargées à la demande et la
construction refuse toute DLL hors de `build/agent-windows/imports-autorisees.txt`. La CI ne lance jamais
le binaire : ces cas se jouent sur de vraies VM, **avant** la publication des agents.

| Cas | Attendu |
|---|---|
| Server 2022 Core (et 2019 Core) vierge, **sans** `Server-Media-Foundation` : `rmm-agent.exe --version`, sous un **compte standard** (non administrateur), avant toute installation | `rmm-agent <version>` sur une ligne, code 0 (`echo %ERRORLEVEL%`), `C:\ProgramData\rmm` toujours absent. Option ajoutée par #335 : absente des agents 0.17.16 et antérieurs |
| même VM : installation avec un jeton d'enrôlement | service créé, machine en ligne dans la console, inventaire remonté |
| même VM : prise en main à distance | image en **tuiles JPEG** (encodeur « JPEG » dans la console), journal de l'assistant : « Media Foundation absente (Server Core, Windows N) : repli JPEG » |
| même VM : bouton Ctrl+Alt+Suppr | rien n'est envoyé ; la console affiche « Ctrl+Alt+Suppr indisponible sur cet appareil : Windows sans sas.dll (Windows Server Core) » et grise le bouton ; journal du service : « Ctrl+Alt+Suppr indisponible sur ce poste » |
| même VM après `Install-WindowsFeature Server-Media-Foundation` (sans redémarrage), nouvelle session | H.264 logiciel |
| Windows 10/11 **N** sans Media Feature Pack | agent installé, prise en main en JPEG, Ctrl+Alt+Suppr envoyé |
| Windows 10/11 ordinaire (non-régression) | prise en main en **H.264** (matériel ou logiciel), Ctrl+Alt+Suppr ouvre l'écran de sécurité (stratégie `SoftwareSASGeneration` réglée) |

Résultats : à reporter ici (date, build de Windows, version de l'agent).

### Écran noir sur Server Core sans GPU (issue #334) : diagnostic

**Cause non établie.** Sur Server 2022 Core (20348.587) en VM sans GPU, la visionneuse reste noire. L'agent
journalise désormais de quoi la trouver ; cette recette ne valide pas une correction de l'image.

VM Server 2022 Core (build 20348), affichage VGA standard, **sans GPU ni `Server-Media-Foundation`**. Le serveur
RMM doit être au moins à la version de l'agent installé : la passerelle refuse un agent plus récent.

1. Récupérer le binaire : `seve ci download <run agent-windows> -n agent-windows -D out` ; copier
   `out/x86_64-pc-windows-msvc/rmm-agent.exe` sur la VM, dans `C:\recette\`. Un artefact est gardé 30 jours.
2. Agent déjà présent : `C:\recette\rmm-agent.exe uninstall`, **sans** `--purge` (l'identité est gardée).
   Installer ensuite, vers le même serveur :
   `C:\recette\rmm-agent.exe install --server-url <wss://…> --pin <empreinte SHA-256>`. Sur une VM vierge,
   ajouter `--enrollment-token-file <fichier>`.
3. Ouvrir une session sur la console de la VM (noVNC), invite de commandes visible, et taper `cls`.
4. `del C:\ProgramData\rmm\logs\desktop-helper.log`
5. Ouvrir la prise en main depuis la console RMM, la garder 3 minutes, puis la fermer.
6. Dans noVNC, taper `dir C:\Windows\System32` pour remplir l'écran. Rouvrir la prise en main 10 s.
7. Relever `type C:\ProgramData\rmm\logs\desktop-helper.log` et `tasklist /fi "imagename eq dwm.exe"`, et
   noter ce que montre la visionneuse.
8. Prise en main ouverte, dans PowerShell : `Set-DisplayResolution -Width 1024 -Height 768 -Force`, attendre
   10 s, relever de nouveau le journal.
9. `Install-WindowsFeature Server-Media-Foundation`, puis refaire les étapes 3 à 7 (H.264).

| À vérifier | Attendu |
|---|---|
| tentatives DXGI (étape 7) | **une** ligne INFO « duplication DXGI indisponible : capture GDI » par session, avec `0x887a0004`, et non une toutes les 5 s |
| relevé | **une** ligne INFO « relevé de la capture GDI » par session, environ 2 s après l'ouverture |
| écran entièrement noir | **une** ligne WARN « image clé entièrement noire » par session |
| capture refusée par Windows | **une** ligne WARN « capture d'écran en échec » avec la fonction et le code (`0x00000000` : GDI n'a pas donné de code) |
| changement de résolution (étape 8) | une nouvelle ligne INFO DXGI (même code, ou « écran introuvable parmi les sorties ») : la tentative repart aussitôt |

Lecture des relevés (`non_noirs_*` = nombre de pixels non noirs, jamais leur contenu) :

| Relevé | Conclusion |
|---|---|
| `session` différent de `console`, `station` autre que `WinSta0`, ou `bureau` autre que celui affiché | l'assistant ne lit pas le bon bureau |
| `non_noirs_captureblt` à 0, une autre variante > 0 et plus grande après l'étape 6 | cette variante lit l'écran : l'adopter pour ce cas |
| toutes les variantes à 0 | GDI ne voit pas l'affichage : chercher une autre source d'image. L'absence de `dwm.exe` est un indice, pas une preuve |
| `non_noirs_captureblt` > 0 mais identique avant et après l'étape 6 | capture figée ou partielle (fenêtres absentes) |
| `non_noirs_captureblt` nettement plus grand après l'étape 6, visionneuse noire | la capture fonctionne : chercher après elle (encodeur, relais, visionneuse) |

**À essayer** (message de la visionneuse, #409, jamais joué sur un Server Core) : la console à jour, l'agent
inchangé. Ouvrir la prise en main sur la VM dont l'image est noire : après environ 2 s, un bandeau au-dessus de
l'image dit que l'appareil n'envoie qu'une image noire, sans masquer les commandes ; en « voir seulement », il ne
dit pas que le clavier et la souris sont transmis. Si une fenêtre devient visible, le bandeau disparaît aussitôt.
Sur un poste Windows ordinaire, il n'apparaît ni à l'ouverture, ni au changement de résolution ou de moniteur.

## Défauts trouvés

| Défaut | Constat | Suite |
|---|---|---|
| **X1** — winget : source non précisée | **Étapes** : Windows 11 Entreprise (évaluation) 26300 tel qu'installé depuis l'ISO de Microsoft (App Installer **1.21.10120**), déploiement d'une version `winget` `Notepad++.Notepad++` sans argument. **Attendu** : installation. **Observé** : `failed`, code `-1978335138` (`0x8A15005E`) en 7 s ; journal winget : « Failed when searching source: msstore … The server certificate did not match any of the expected values » puis « The following packages were found among the working sources. Please specify one of them using the --source option », source `winget`. **Cause** : la ligne de commande de l'agent (`crates/agent-windows/src/package/winget.rs`, `command_line`) n'a pas `--source winget` ; quand la source `msstore` est en erreur (épinglage de certificat périmé des anciennes versions d'App Installer), winget refuse de choisir seul. L'essai avait réussi sur la VM ARM64 (version d'App Installer non relevée). **Contournement** vérifié : `install_args: ["--source","winget"]` | **corrigé** (`bbb8601`, ADR 0005 décision 4) : l'agent passe `--source winget` par défaut, ou la source précisée par la version (`msstore` pour le Microsoft Store), et rien si `install_args` en contient déjà une ; testé en CI, **vérifié sur la VM x64** le 29/11/2026 ([revérification](#revérification-des-défauts-x1-et-x2)) |
| **X2** — bureau sécurisé non annoncé à un spectateur qui arrive | Un spectateur qui ouvre la visionneuse ou rejoint la session alors que le poste est **déjà** sur le bureau sécurisé ne reçoit pas `desktop_changed: secure` : `Pipeline::step` (`crates/desktop/src/pipeline.rs`) n'émet ce message qu'au **changement** de bureau, et l'annonce faite à l'arrivée d'un spectateur (image clé) ne contient que `screens` et `encoder` ; le relais ne garde pas l'état. Constaté une fois (spectateur arrivé pendant l'invite UAC, `desktop_changed: default` reçu seulement au retour) ; lecture du code concordante. Conséquence : le bandeau « Bureau sécurisé » de la console (`DesktopView.vue`) n'apparaît pas pour ce spectateur | **corrigé** (`98360f1`) dans le relais (`crates/server-relay`) : la dernière annonce `desktop_changed` de la session est gardée et rejouée à chaque spectateur qui arrive (agent inchangé, les agents déployés en bénéficient), puis au spectateur en retard qui repart d'une image clé (`0c08954`) ; testé en CI, **vérifié sur la VM x64** le 29/11/2026 pour le spectateur qui arrive ([revérification](#revérification-des-défauts-x1-et-x2)) |

Remarques (non bloquantes) : la boîte de consentement apparaît sans le focus clavier ; l'invite UAC
d'un processus lancé en arrière-plan reste dans la barre des tâches tant qu'on ne clique pas dessus
(comportement de Windows, pas de l'agent).

## Revérification des défauts X1 et X2

- **Date** : 2026-11-29, `main` = `bbb8601`.
- **Serveur** : images amd64 `rmm-{server,console,caddy}:bbb860125659` (run `images` `r_fabjzrmwy4yyjonn`),
  chargées par `docker load` sur la VM serveur après une sauvegarde `pg_dumpall` (fichier 600) ;
  `RMM_*_IMAGE` du `.env` mis à jour, `docker compose up -d` (§ 10 de
  [`installation.md`](../exploitation/installation.md#10-montée-de-version)). Migration **12**
  (« paquets source winget ») appliquée au démarrage (colonne `winget_source` et contrainte
  `package_versions_winget_source_kind` présentes) ; l'agent 0.1.0 en place s'est reconnecté **2 s**
  après le démarrage de `rmm-server`.
- **Agent** : `main` donne la version 0.1.0, celle déjà installée (une campagne vers 0.1.0 serait
  `skipped`), et la version 0.1.0 du catalogue est l'ancien binaire (`ef97f182…5e26`, sans le correctif
  X1). Comme pour la première recette, la version a été distinguée par le binaire de recette
  `agent-windows-recette.yml` sur `main` (run `r_iv7fhehgq86k8fqo`) : **`0.1.1-recette.20261129162816`**,
  même commit `bbb8601`, feature `recette` (inactive sans `RMM_RECETTE_SCM`), sha256 `53f00c91…69ab`.
  Le binaire livré du même commit (`agent-windows.yml`, run `r_q8muq6m04vowibhw`, version 0.1.0, sha256
  `e1f337c4…1979`) n'a pas été installé. Le poste reste en version de recette (avec le correctif X1).
- **Mise à jour par campagne** (publication `PUT /api/v1/agent-releases`, campagne d'une machine,
  `rollback_after_secs` 120) : **OK** — `pending` → `verified` en 11 s → `succeeded`, campagne
  `completed` **79 s** après sa création, service sur `rmm-agent-0.1.1-recette….exe`, seul fichier de
  `C:\Program Files\rmm\`. Téléchargement et vérification : 0,3 s. Les 60 s viennent de la relance par
  le gestionnaire de services : c'était le **troisième** redémarrage volontaire du service en 24 h
  (journal Système 7031 « s'est produit 3 fois », relance à 5 s, 30 s puis 60 s, remise à zéro après un
  jour, comme le décrit [`binaires-agent.md`](../exploitation/binaires-agent.md)) ; la première recette,
  au premier redémarrage, avait mis 14 s.
- **App Installer du poste** : passé de 1.21.10120 (première recette) à **1.29.379** (winget 1.29.380,
  installé à 14 h 17 UTC le jour même, après la première recette ; origine non établie, probablement la mise à jour automatique des applications du Store). Avec cette version, la source `msstore` répond : la panne
  d'origine (certificat de `msstore`) ne se produit plus d'elle-même. Elle a été **reproduite** pour
  l'essai : une ligne du fichier `hosts` du poste envoyait `storeedgefd.dsx.mp.microsoft.com` vers la
  VM serveur (erreur TLS sur la source `msstore`), retirée ensuite.

| Essai X1 (Notepad++ `Notepad++.Notepad++`, désinstallé avant chaque essai) | Résultat |
|---|---|
| **Contrôle** : ancien agent 0.1.0, version sans argument, `msstore` en panne | **ÉCHEC attendu** — `failed`, `0x8A15003B` en 3 s ; journal winget : « Failed when searching source: msstore … SSL Error … The following packages were found among the working sources. Please specify one of them using the --source option ». C'est le refus du défaut X1 (winget 1.29 rend le code de l'erreur de la source plutôt que `0x8A15005E`) |
| Agent corrigé, version **sans argument**, `msstore` en panne | **OK** — `succeeded`, code 0, 8 s d'installation (16 s du déploiement au résultat), empreinte de l'installeur vérifiée par winget, aucune mention de `msstore` dans le journal |
| Agent corrigé, version avec `install_args: ["--source","winget"]`, `msstore` en panne | **OK** — `succeeded`, code 0, 8 s (11 s au total) : la source donnée par la version est gardée, sans second `--source` (winget 1.29 refuse un `--source` doublé : `0x8A150002`, arguments invalides, essayé à la main) |
| Agent corrigé, version sans argument, sources saines | **OK** — `succeeded`, code 0, 11 s au total |
| Source **`msstore` déclarée** : paquet « Notepads App » (`9NHL4NSC67WM`), version créée par l'API avec `winget_source: "msstore"` (rendu tel quel par l'API) | **OK** — `succeeded`, code 0, 16 s au total ; application installée pour la machine (paquet provisionné). La limite attendue (certificat `msstore` du poste) ne s'est pas présentée avec App Installer 1.29 |
| Nettoyage | Notepad++ désinstallé (`msiexec /x`, code 0), Notepads App retirée (`Remove-AppxProvisionedPackage`, `Remove-AppxPackage -AllUsers`), `hosts` restauré |

| Essai X2 (client `desk-actions.mjs` sur le poste du développeur, groupe en consentement `none`) | Résultat |
|---|---|
| Spectateur 1 ouvre la session, puis `secure_attention` (Ctrl+Alt+Suppr par le service) | `desktop_changed: secure` reçu 0,8 s après l'ordre ; menu Ctrl+Alt+Suppr affiché (bureau Winlogon) |
| Spectateur 2 rejoint la session (`joined: true`) **pendant** le bureau sécurisé, 5 s plus tard | **OK** — premier message reçu : `desktop_changed: secure`, puis `screens`, `encoder`, puis la **première image, clé**, sur le bureau sécurisé. Avant `98360f1`, ce spectateur ne recevait rien de tel |
| Retour au bureau normal (Échap envoyé par le spectateur 1, 45 s plus tard) | **OK** — `desktop_changed: default` reçu par **les deux** spectateurs, au même instant |
| Spectateur en retard qui repart d'une image clé (`0c08954`) | **non provoqué** : il faut que le canal du relais déborde (`Lagged`) pour ce spectateur ; un client Node qui lit tout ne prend pas de retard, et le provoquer demanderait un client qui cesse de lire, non disponible. Couvert par le test du relais en CI seulement |

`desk-actions.mjs` journalise désormais l'arrivée de la première image (clé ou non, bureau courant)
pour situer les annonces de contrôle par rapport à elle.

Non vérifié lors de cette revérification : le champ « source winget » dans la **console** (formulaire de
version, page du paquet), faute de navigateur connecté à cette instance (voir ci-dessous), et le
bandeau « Bureau sécurisé » lui-même dans la visionneuse : seul le message qui l'allume a été constaté.

## Non vérifié, et pourquoi

| Point | Raison |
|---|---|
| Visionneuse dans **Chrome** (WebCodecs, décodage, affichage), écrans de la console avec ces données | la console du serveur x64 (`https://console.x64.localhost:9443`) présente le certificat de l'autorité interne de Caddy, que Chrome refuse sans action de l'utilisateur, et la connexion demande le mot de passe de l'administrateur, que seul l'utilisateur tape. Préparé : tunnel, comptes, racine de l'autorité dans `~/.rmm-vm-x64/caddy-local-root.crt` |
| Latence méthode **B** (verre à verre), encodeur **matériel**, vrai double écran | VM sans écran physique ni GPU ; une machine physique avec carte graphique reste nécessaire |
| Saisie du mot de passe Windows depuis la visionneuse (3b, 3c) | règle de la recette : l'agent de recette ne saisit aucun mot de passe |
| Clics sur chaque écran (critère 5), P3, critère 1 sur 10 machines | une seule machine ; non joué |
| Cas 6 et 7 de l'auto-mise à jour | voir ci-dessus |
| Lot 5 critères 2, 3, 5, 6, paquet `.exe` | non joués |
