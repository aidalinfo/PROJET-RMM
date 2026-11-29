# Recette de l'agent Linux sur des machines x86_64 réelles (KVM) : Debian 13 X11 et Rocky Linux 9

- **Date** : 2026-11-29, de 18 h 05 à 19 h 05 (heure de Paris ; les VM sont en UTC).
- **Postes** : deux VM KVM sur l'hyperviseur Proxmox VE 9.2 `sd-148476` (AMD EPYC 7281,
  virtualisation matérielle, **pas d'émulation**), même pont privé NAT que le serveur, 2 vCPU
  (`x86-64-v2-AES`), 2 Go, disque 20 Go, affichage virtuel `std` (pilote `bochs-drm`) :
  - **VM 9202, Debian 13.x « trixie » amd64** : image officielle `debian-13-genericcloud-amd64.qcow2`
    (SHA-512 vérifiée contre `SHA512SUMS`, `7f1d06b6…398dab2`), cloud-init (compte `debian`). Le noyau
    `-cloud` n'a pas de pilote d'affichage (ni `/dev/dri` ni `/dev/fb0` : Xorg ne démarre pas) : remplacé
    par `linux-image-amd64` 6.12.118. Bureau **X11** : `xserver-xorg-core` 21.1.16 (pilote
    `modesetting`), **XFCE 4.20**, **LightDM** 1.32 avec ouverture automatique de la session du compte
    `utilisateur` (session `x11` sur `seat0`, `DISPLAY=:0`), écran 1920×1080, `zenity` et
    `libnotify-bin` (consentement), disposition du clavier `fr` pendant les essais d'entrée.
  - **VM 9203, Rocky Linux 9.9 x86_64** : image officielle
    `Rocky-9-GenericCloud-Base-9.9-20261112.0.x86_64.qcow2`, SHA-256 `4f88f420…4846d50e` égale à son
    fichier `CHECKSUM`, lui-même **signé** par la clé de publication de Rocky (`702D426D350D275D`, signature
    GPG vérifiée bonne). SELinux **`Enforcing`**, glibc 2.34, pas de session graphique. Rocky 9 plutôt que
    Rocky 10 ou Fedora : c'est la distribution RPM de la liste **supportée**
    ([`agent-linux.md`](../exploitation/agent-linux.md) § 1) ; Rocky 10 et Fedora y sont « non supportés ».
- **Serveur** : la VM Debian 13 de la [recette Windows x86_64](lot-x86_64-windows.md), pile
  `deploy/compose` de production, images `rmm-*:bbb860125659`. Agent joint par `agents.x64.localhost` →
  10.20.0.200 (fichier `hosts` des postes), console par le tunnel SSH du poste du développeur.
- **Agent** : run `agent-linux` n° 34 (`r_puxiurriewp399i3`, vert, `main` = `de29096`), version 0.1.0,
  non signé (`"signed": false`), toutes les empreintes de `manifest.json` vérifiées :
  `rmm-agent_0.1.0-1_amd64.deb` (`78022ef8…1798fa4`) et `rmm-agent-0.1.0-1.x86_64.rpm`
  (`97cc049d…61f6fa6036`), binaire x86_64 lié à glibc 2.34 au plus. Le workflow produit bien les
  `.rpm` x86_64 et aarch64.
- **Clients** : [`tools/recette/`](../../tools/recette/README.md), depuis la VM serveur (**réseau local**,
  `files-lan.sh`, `desk-lan.sh`) ou le poste du développeur (**à distance**, Internet puis tunnel SSH).
  Ajouts de cette recette : `run.sh` prend l'interpréteur dans `RMM_RUN_SHELL` (`sh`, `bash`) ;
  `term.mjs` sait envoyer un redimensionnement (`@resize:132x43`) et fermer sans `exit` (`@close`) ;
  `desk-actions.mjs` sait envoyer la molette (`wheel:<dy>`) et enregistre, en JPEG (seul codec de
  l'agent Linux), la dernière tuile reçue à chaque position (`snap:<nom>` → `<nom>/<x>-<y>.jpg`).

> Ce que cette recette **ne** couvre **pas** : une machine physique (carte graphique, deux écrans réels),
> une session **GNOME sur Xorg** (le bureau essayé est XFCE), une session **Wayland** (refus attendu, non
> provoqué), Ubuntu et AlmaLinux sur VM (essais d'installation en CI seulement), la visionneuse dans un
> navigateur.

## Installation, enrôlement, inventaire

| Vérification | Debian 13 (9202, `.deb`) | Rocky Linux 9 (9203, `.rpm`) |
|---|---|---|
| Installation du paquet | **OK** — `apt-get install ./rmm-agent_0.1.0-1_amd64.deb` ; service installé non activé ; `/etc/rmm-agent` et `/var/lib/rmm-agent` en 0700 root | **OK** — `dnf install ./rmm-agent-0.1.0-1.x86_64.rpm` ; idem ; contextes SELinux `bin_t` (binaire), `etc_t`, `var_lib_t` |
| Enrôlement (jeton : fichier `umask 077` copié par `scp`, `--enrollment-token-file`, effacé par `shred -u`) | **OK** — `install` → service activé et démarré ; jeton effacé de `agent.toml` (0600), clé `agent.key` 0600 créée sur le poste. Enrôlé **4 s après** la correction du fichier `hosts` (voir « Environnement » : cloud-init l'avait réécrit au redémarrage) | **OK** — enrôlé et connecté **0,6 s** après `install` |
| Inventaire | **OK** — `os_family: linux`, « Debian GNU/Linux » 13 (trixie), noyau 6.12.118+deb13-amd64, **arch `x86_64`**, QEMU, 2 cœurs, 2 Go, disques `/` (ext4) et `/boot/efi`, interfaces et adresses, utilisateurs connectés `debian` (SSH) et `utilisateur` (console), **559** paquets dpkg, capacités `inventory`, `command`, `terminal`, `files`, `desktop`, `packages`, `self_update` | **OK** — « Rocky Linux » 9.9 (Blue Onyx), noyau 5.14.0-741.22.1.el9_9.x86_64, **arch `x86_64`**, disques xfs, **426** paquets rpm, mêmes capacités, aucun utilisateur connecté |
| Avertissement « distribution non supportée » | absent (attendu : Debian 13 supportée) | absent (Rocky 9 supportée) |
| `kill -9` du processus de l'agent | **OK** — relancé par systemd en **5,1 s** (`RestartSec=5s`), reconnecté 5 ms après | **OK** — 5,1 s, reconnecté 5 ms après |
| Redémarrage de la VM (`systemctl reboot`) | **OK** — hors ligne à +4 s, **en ligne à +20 s** ; session X11 de `utilisateur` rouverte, 1920×1080 | **OK** — hors ligne à +1 s, **en ligne à +20 s** |
| SELinux | — | aucun refus AVC (`ausearch -m avc,user_avc`) après installation, commandes, terminal, transferts, déploiement et redémarrage ; agent en `unconfined_service_t` |

## Commandes (lot 2)

Script : `id`, `uname -m`, distribution, « accents : éàçù € », variables d'environnement, `pwd`, une
ligne sur stderr, `exit 4` ; `run.sh` avec `RMM_RUN_SHELL`.

| Vérification | Résultat |
|---|---|
| `sh` et `bash` en root (`system`), sur les deux postes | **OK** — `uid=0(root)`, `x86_64`, accents intacts, stderr séparé, **code 4** restitué ; 4 à 16 ms d'exécution (`completed`) ; sous Rocky, contexte `system_u:system_r:unconfined_service_t:s0` |
| `bash` en **`logged_on_user`**, Debian (session X11 ouverte) | **OK** — `uid=1001(utilisateur)` avec ses groupes, `HOME=/home/utilisateur`, `DISPLAY=:0`, `XDG_RUNTIME_DIR=/run/user/1001`, répertoire de travail `/home/utilisateur`, code 4 |
| `bash` en `logged_on_user`, Rocky (personne à la console) | **refus attendu** — `failed` sans exécution : « aucun utilisateur connecté à la console du poste (session locale active de systemd-logind) : choisir le contexte SYSTEM » ; jamais de repli sur root |

## Terminal (lot 2)

Client `term.mjs` (100×30 à l'ouverture), à distance.

| Vérification | Résultat |
|---|---|
| `bash` en root, Debian : saisie et réponse | **OK** — `root`, pseudo-terminal `/dev/pts/0`, `read -p "nom ? "` avec la réponse « Jean-Éloi » renvoyée intacte, `exit 7` → trame `exited` (`exit_code: 7`), fermeture 1000 « fin côté agent : processus terminé » |
| **Redimensionnement** | **OK** — `stty size` : `30 100` à l'ouverture, **`43 132`** après la trame `resize` 132×43 (`tput cols` : 132) |
| `sh` en root, Rocky | **OK** — `/bin/sh`, `exit 7` restitué |
| `sh` en `logged_on_user`, Debian | **OK** — `uid=1001(utilisateur)`, `DISPLAY=:0`, `exit 7` |
| `bash` en `logged_on_user`, Rocky | **refus attendu** — session close par l'agent (`no_interactive_session`), audit `channel.refused` et `terminal.close` « refusée par l'agent : no_interactive_session » |
| **Fermeture sans `exit`** (spectateur parti pendant `sleep 4242` au premier plan et `sleep 4343 &` en arrière-plan) | **OK, après 60 s** — les deux `sleep` et le `bash` restent vivants pendant le délai de grâce du relais (`viewer_grace` = 60 s, pour qu'un technicien puisse revenir), puis l'agent reçoit « fermée par le relais » et **tout le groupe est tué** : plus aucun processus enfant de l'agent, 61 s après le départ du spectateur sous Debian comme sous Rocky |

## Transfert de fichiers (lot 6)

Client `files.mjs` sur la VM serveur (réseau local), fichier aléatoire de **200 Mo** (209 715 200 octets,
sha256 `cda091e4…1d363c`), écrit dans `/var/tmp` des postes (`/tmp` est un tmpfs de 1 Go sous Debian 13).

| Essai | Debian 13 | Rocky Linux 9 |
|---|---|---|
| Envoi vers le poste, coupure côté client après 80 Mo (`--cut`), **reprise** sous le même `transfer_id` au décalage annoncé par l'agent (80 216 064) | **OK** — 1,6 s + 2,4 s, empreinte rendue par l'agent égale ; `sha256sum` sur le poste identique ; fichier à root 0644 | **OK** — 2,2 s pour la reprise, empreinte égale, `sha256sum` identique ; contexte SELinux `tmp_t` |
| Récupération, coupure après 100 Mo, reprise au décalage reçu | **OK** — 1,6 s + 2,1 s, **EMPREINTE OK**, `sha256sum` du fichier reçu identique | **OK** — 2,0 s pour la reprise, EMPREINTE OK, identique |
| Débit (VM à VM) | environ **50 Mo/s** en envoi, **55 Mo/s** en récupération | du même ordre |
| Empreinte annoncée fausse (`--bad-sha`) | **refusé** — `failed`, code `integrity` (« fichier écarté ») ; ni fichier ni `.rmm-*.part` sur le poste | **refusé**, idem |

## Déploiement de paquets (lot 5)

Paquets tirés des dépôts officiels des distributions (`apt-get download`, `dnf download`, signature du RPM
vérifiée par `rpm -K`), publiés dans le dépôt du serveur (`PUT /api/v1/package-versions/{id}/file`) :
l'empreinte rendue par le serveur est **identique** à celle du fichier dans les deux cas.

| Essai | Résultat |
|---|---|
| `.deb` : `qemu-guest-agent` 1:10.0.13+ds-0+deb13u1 (`7d7d6be6…343abd`) vers Debian 13 | **OK** — `succeeded`, code 0, **3,7 s** de la prise en charge à la fin ; journal `apt-get` dans le résultat ; paquet installé (`dpkg -l`), cache `/var/cache/rmm-agent/packages/` vidé |
| `.rpm` : `tree` 1.8.0-10.el9 (`a08b806d…245eeb`) vers Rocky 9 | **OK** — `succeeded`, code 0, **1,3 s** ; journal `dnf` (« Installed: tree-1.8.0-10.el9.x86_64 … Complete! ») ; `rpm -q tree` ; cache vidé ; aucun refus SELinux |

## Bureau distant X11 (VM Debian 13)

Le bureau distant Linux est implémenté pour X11 ([ADR 0010](../adr/0010-bureau-distant-x11.md)) : un
assistant `rmm-agent desktop-helper` lancé sous le compte de l'utilisateur de la console capture la
fenêtre racine par `GetImage` (sans MIT-SHM) et l'envoie en **tuiles JPEG** (pas de H.264) ; les
entrées passent par XTEST.

### Ouverture, image, entrées

Client `desk-actions.mjs`, groupe en consentement `none`.

| Vérification | Résultat |
|---|---|
| Ouverture | **OK** — assistant lancé (« assistant de bureau X11 connecté au serveur X », `user=utilisateur session=1`) ; `screens` : un écran `Virtual-1` 1920×1080 ; `encoder` : `jpeg_tiles`, `hardware: false` ; **première image clé 0,3 à 0,5 s** après l'ouverture de la jambe spectateur |
| Image reçue | **OK** — 510 tuiles d'une image clé 1920×1080, réassemblées : bureau XFCE lisible (panneau, terminal animé, fenêtre de contrôle) |
| Souris (déplacement, clic) | **OK** — `click:960,700` : `xev` sur le poste reçoit `ButtonPress` bouton 1 à `root:(960,700)` |
| Clavier (position physique, disposition `fr` du poste) | **OK** — `KeyQ` → `a`, `KeyW` → `z`, `Digit1` → `&`, Maj+`Digit1` → `1`, `Semicolon` → `m` : la disposition du **poste** s'applique, comme l'annonce `keymap.rs` |
| Molette | **OK** — `wheel:-120` → un bouton 5 (vers le bas), `wheel:240` → deux boutons 4 |
| Session sans affichage (Rocky, aucune session graphique) | **refus attendu** — `no_interactive_session` (audit `channel.refused`, `desktop.close` « refusée par l'agent ») |
| Déconnexion de l'utilisateur pendant la prise en main (`loginctl terminate-session`) | **OK** — l'agent détecte le changement de session (« la session de la console a changé : bureau fermé ») et ferme le canal **en moins d'une seconde** (« fin côté agent : capture arrêtée ») ; l'écran de connexion LightDM qui suit n'est pas pris en main (limite connue de l'ADR 0010) |

### Consentement

| Mode | Résultat |
|---|---|
| `prompt`, sans réponse | **OK** — `zenity --question` bilingue « Prise en main à distance / Remote control » (nom du technicien, écran, clavier et souris), **avec le focus clavier** ; fin `consent_timeout` à **21,5 s** |
| `prompt`, Échap | **OK** — `consent_denied` |
| `prompt`, Entrée | **OK** — images 5 s après l'ouverture (temps de la réponse) |
| `notify` | **OK** — notification XFCE bilingue « … prend la main sur ce poste à distance … » (vue sur l'image reçue), session ouverte sans attendre |
| `none` | rien d'affiché |

Remarque : une session encore dans son délai de grâce (60 s après le départ du dernier spectateur) est
**rejointe** sans nouvelle question, même si le mode du groupe vient de passer à `prompt`. C'est le
comportement prévu pour un spectateur qui revient ; à savoir quand on change le mode d'un groupe.

### Mesures

Client `desk-mesure.mjs` : un `ping` par seconde, déplacements de souris à 20 Hz, qualité par défaut.

| Mesure (1920×1080, tuiles JPEG logicielles) | Contenu lourd : terminal 80×20 qui défile en continu | Contenu léger : chronomètre sur une ligne, réseau local | Contenu léger, à distance |
|---|---|---|---|
| Durée, images | 73 s, 515 images | 63 s, 521 images | 43 s, 356 images |
| **Cadence** | **7,1 img/s** | **8,3 img/s** | 8,3 img/s |
| Débit | 7,0 Mbit/s | 0,56 Mbit/s | 0,53 Mbit/s |
| « Aller-retour » (`ping` → `pong`) | médiane 77 ms, p95 135, max 151 | médiane **62 ms**, p95 119, max 129 | médiane 104 ms, p95 160, max 7021 (un arrêt de 7 s au début) |
| Latence entrée → image (méthode A, sans décodage ni affichage) | médiane 78 ms, p95 144, max 233 (n = 1384) | médiane **65 ms**, p95 119, max 131 (n = 1189) | médiane 99 ms, p95 153 (n = 647) |
| CPU de la capture (stats de l'agent, % de la machine) | 14,4 % | 12,1 % | 12,6 % |
| `top` sur le poste | **Xorg 98 %** d'un cœur, assistant 15 % | Xorg **7 %** sans prise en main → **94 %** pendant | — |

Plein écran qui défile en continu (terminal maximisé) : **4,9 img/s**, 12,9 Mbit/s, latence médiane
115 ms, aller-retour médian 140 ms.

**Lecture.** La cadence plafonne à **7 à 8 img/s** en 1920×1080 sur ce poste, quel que soit le
contenu, et ce n'est ni le réseau ni l'agent : c'est le **serveur X** qui sature (un cœur entier) à
servir les `GetImage` de l'écran complet par la socket X, sans mémoire partagée et sans GPU (rendu
logiciel). C'est la limite assumée de l'ADR 0010 (« sans MIT-SHM ni H.264, chaque image traverse la
socket X… ; suites : MIT-SHM ») ; elle est ici **chiffrée**. Le critère 1 du lot 4 (latence perçue
< 200 ms) est tenu en médiane (65 à 115 ms selon le contenu, méthode A), mais l'« aller-retour » affiché
par la console est 10 fois celui de l'agent Windows sur la même infrastructure (62 ms contre 6 ms en
réseau local), ce qui laisse penser que le `pong` attend la fin de la capture en cours. Non analysé plus
loin ; à revoir avec MIT-SHM.

**Second technicien.** Le compte `tech@…` rejoint la session au bout de 12 s (`joined: true`) : mêmes
images (7,1 img/s), son propre aller-retour (médiane 68 ms) ; un seul assistant ; CPU de l'assistant
**14,6 % avec un spectateur, 14,9 % avec deux**.

## Environnement : écarts rencontrés (pas des défauts du produit)

| Constat | Suite |
|---|---|
| Image Debian `genericcloud` : le noyau `-cloud` n'a aucun pilote d'affichage ; Xorg ne trouve ni `/dev/dri` ni framebuffer et LightDM n'ouvre aucune session | noyau `linux-image-amd64` installé, noyaux `-cloud` retirés. À dire à qui préparerait un poste de test à partir d'une image cloud |
| cloud-init réécrit `/etc/hosts` à chaque démarrage (Debian et Rocky) : l'entrée `agents.x64.localhost` disparaît, le nom se résout alors en `::1`/`127.0.0.1` (`.localhost`) et l'agent reçoit « Connection refused » | entrée ajoutée aux modèles `/etc/cloud/templates/hosts.{debian,redhat}.tmpl`. L'agent a retenté seul et s'est connecté dès le nom corrigé (moins de 5 s) : comportement attendu |

## Défauts trouvés

Aucun défaut bloquant. Points relevés :

| Point | Constat | Suite |
|---|---|---|
| Cadence du bureau X11 | 7 à 8 img/s en 1920×1080, serveur X saturé par `GetImage` (voir « Mesures ») | limite **déjà assumée** par l'ADR 0010 ; MIT-SHM reste la suite proposée. Pas de correctif ici |
| « Aller-retour » du bureau X11 | médiane 62 ms en réseau local contre 6 ms pour l'agent Windows | hypothèse : `pong` servi après la capture en cours ; non vérifiée dans le code |

## Non vérifié, et pourquoi

| Point | Raison |
|---|---|
| Session **Wayland** (refus « session X11 requise ») | bureau XFCE sous X11 seulement sur cette VM |
| GNOME sur Xorg, KDE (`kdialog`), deux écrans, écran de connexion | non installés ; une seule tête d'affichage virtuelle |
| Ubuntu 24.04/26.04, AlmaLinux 9 sur VM ; Rocky 10, Fedora | essais d'installation en CI seulement pour les supportés ; Rocky 10 et Fedora non supportés (`agent-linux.md` § 1) |
| Auto-mise à jour de l'agent Linux | pas de seconde version Linux publiée pour cette recette |
| Coupure du **réseau** du poste pendant un transfert (reprise après vraie coupure) | seule la coupure côté client (`--cut`) a été jouée |
| `apt-get purge` / `dnf remove` sur VM | les agents restent installés (VM laissées en service) ; couvert par les essais d'installation en CI |
| Visionneuse et terminal dans un navigateur | même raison que pour la recette Windows (certificat interne de Caddy, mot de passe à taper par l'utilisateur) |

## Revérification du défaut L1 (29/11/2026, soir)

Agent `.deb` amd64 de `4784cb6` (run `r_mca5l2ui34ouafwt`, correctif `894facb`) installé sur la VM 9202 par
`dpkg -i`, même contenu léger que les mesures ci-dessus (chronomètre sur une ligne dans un terminal XFCE),
`desk-mesure.mjs` lancé depuis la VM 9200 (réseau local), 63 s :

| Mesure | Avant (`de29096`) | Après (`4784cb6`) |
|---|---|---|
| Cadence | 8,3 img/s (521 images) | 8,3 img/s (521 images) |
| « Aller-retour » (`ping` → `pong`) | médiane 62 ms, p95 119, max 129 | médiane **2 ms**, p95 6, max 6 |
| Latence entrée → image (méthode A) | médiane 65 ms, p95 119 | médiane 65 ms, p95 119, max 133 (n = 1188) |
| CPU de la capture (stats de l'agent) | 12,1 % | 12,5 % |
| `top` sur le poste | Xorg 94 % | Xorg 90 %, assistant 10 % |

L'aller-retour affiché par la console mesure maintenant le réseau, comme sous Windows ; la cadence et la
latence entrée → image restent bornées par le serveur X (ADR 0010). Une première mesure sur écran immobile
(aucune image envoyée, latence entrée → image non significative) a confirmé l'aller-retour à 2 ms.

