# Recette du bureau distant Linux sous Wayland : GNOME et KDE Plasma (ADR 0025)

- **Date** : 2026-12-01, de 14 h à 18 h 30 (heure de Paris ; les VM sont en UTC).
- **Décision recettée** : [ADR 0025](../adr/0025-bureau-distant-wayland.md) (remplace l'ADR 0009) ; note
  d'étude [`wayland-gnome-kde.md`](../reference/wayland-gnome-kde.md).
- **Postes** : VM **aarch64** sous QEMU avec HVF sur un Mac M5, carte `virtio-gpu` (deux sorties pour
  Fedora, la seconde activée par une demande de taille VNC), sans accélération 3D :
  - **Fedora 45** (image Cloud officielle `Fedora-Cloud-Base-Generic-45-1.4.aarch64.qcow2`, SHA-256
    vérifiée contre `Fedora-Cloud-45-1.4-aarch64-CHECKSUM`), 4 vCPU, 6 Go ; **GNOME 51.1** (mutter
    51.1, gnome-shell 51.1, gdm 51.1.1) et **KDE Plasma 6.8.3** (KWin 6.8.3) installés côte à côte,
    **PipeWire 1.6.12** ; ouverture de session automatique (GDM) du compte `tech`, bureau choisi par
    AccountsService ;
  - **Ubuntu 24.04.5 LTS** (VM de recette existante), 4 vCPU, 4 Go ; **GNOME 46** (mutter 46.2) et,
    ajouté pour cette recette, **KDE Plasma 5.27** (KWin 5.27.11, plasma-workspace 5.27.12 de Kubuntu),
    **PipeWire 1.0.5**.
- **Serveur** : pile `deploy/compose` en mode local sur le même Mac, **images arm64 de `ce43eb5`**
  (run `r_02692nthg9pksup1` d'`images.yml`), projet compose distinct (`rmm-wayland`, ports 8081/8444,
  écouteur agents direct 8445) à côté de la pile locale déjà en service, comptes de développement du
  `console-seed`. Agents joints en `wss://10.0.2.2:8445/agent`, certificat épinglé.
- **Agent** : paquets **CI** de `main` (`agent-linux.yml`) : `.rpm` aarch64 de `fbf7ff7`
  (run `r_4oq43j6k5x54mbnd`) sur Fedora, `.deb` arm64 de `1dcbece` (run `r_8cnjc0hbplb77z2c`) sur
  Ubuntu, installés par `dnf`/`apt-get` puis `rmm-agent install` (jeton par l'entrée standard).
  Exception signalée ci-dessous : le correctif « fin de partage » a d'abord été joué sur Fedora avec un
  binaire construit dans la VM.
- **Clients** : [`tools/recette/`](../../tools/recette/README.md) `desk-actions.mjs` (actions, images
  par tuiles JPEG) et `desk-mesure.mjs` (mesures), mêmes appels d'API et même relais que la console ;
  écran du poste relevé dans la VM (`spectacle` sous KDE, flux ScreenCast sous GNOME).

> **Non joué dans un navigateur** : l'extension de pilotage de Chrome n'était pas connectée. Les
> messages de la console (FR/EN) pour `session_locked`, `compositor_refused`, `pipewire_unavailable` et
> `wayland_session` sont vérifiés par les tests unitaires (`desktop-view.spec.ts`,
> `terminal-session.spec.ts`) ; la trame de fin du relais qui les porte l'est ici, par le journal
> d'audit (`desktop.close`, `channel.refused`).

## Essais préalables (spike, avant le code)

| Poste | Résultat |
|---|---|
| Ubuntu 24.04, GNOME 46 — script Python jetable (D-Bus + `pipewiresrc`) lancé hors de la session graphique, sous le compte de l'utilisateur, avec le bus de session | `RemoteDesktop.CreateSession` + `ScreenCast.CreateSession` liée + `RecordMonitor` + `Start` **sans aucun dialogue** ; nœud PipeWire lu (1280×800) ; pointeur déplacé, clic injecté ; indicateur de partage de GNOME affiché |
| Fedora 45, GNOME 51.1 — même script | même résultat |
| Fedora 45, GNOME 51.1 et KDE 6.8.3 — assistant de l'agent construit dans la VM, piloté par un banc qui joue le rôle du service (tubes, trames) | GNOME : prêt en 0,11 s, saisie « bonjour wayland » dans l'éditeur ; session verrouillée → `session_locked` avant toute ouverture. KDE : flux KWin, BGRx 1280×800 en mémoire partagée, prêt en 0,38 s, saisie « bonjour kde » dans Konsole |

## KDE Plasma 6.8.3 (Fedora 45)

| Vérification | Résultat |
|---|---|
| Paquet `.rpm` (CI) | installé ; `/usr/share/applications/rmm-agent-desktop.desktop` livré ; enrôlé et en ligne aussitôt |
| Écrans | deux écrans annoncés : `Virtual-1` 1280×800 (principal), `Virtual-2` 1024×768 à droite |
| Choix d'écran | écran 2 seul (1024×768), puis « tous les écrans » (2304×800, marge noire sous l'écran 2) : images justes |
| Clavier, souris | clic dans Konsole, saisie `ls -l` + Entrée exécutée (disposition du poste) ; molette injectée |
| Écran verrouillé | KWin **continue de partager l'écran de verrouillage**, et la saisie arrive dans le champ du mot de passe (comme sous X11) |
| Consentement « demander » | dialogue `zenity` bilingue affiché sous Wayland ; « Yes » → code 0, session ouverte (première image 7,4 s après la demande, clic compris) ; « No » → `consent_denied` ; sans réponse → `consent_timeout` (18,7 s) |
| Consentement « prévenir » | notification `notify-send` affichée, session ouverte en 0,2 s |
| Consentement « aucun » | aucun dialogue ; session ouverte aussitôt |
| Mesures (`desk-mesure.mjs`, écran 1, 30 s, réseau local) | **17,3 img/s**, 507 kbit/s ; aller-retour médiane 2 ms ; **entrée → image médiane 37 ms**, p95 56 ms, max 92 ms ; CPU de capture 3,1 % |

## GNOME 51.1 (Fedora 45)

| Vérification | Résultat |
|---|---|
| Écrans | deux écrans annoncés comme sous KDE ; « tous les écrans » assemblés |
| Clavier, souris | clic dans l'éditeur de texte, saisie « gnome » arrivée ; indicateur de partage de GNOME affiché (barre du haut) |
| Consentement « demander » | dialogue `zenity` affiché par-dessus l'éditeur ; sans réponse → `consent_timeout` (19,2 s) |
| Session verrouillée à l'ouverture | refus **`display_unavailable (session_locked)`** (audit : « session verrouillée : GNOME interdit le partage d'écran ») |
| Verrouillage **pendant** la prise en main | **défaut D1** (ci-dessous) : image figée ; corrigé par `1dcbece` → fin de la prise en main 3,7 s après le verrouillage, « fin côté agent : capture terminée » |
| Mesures (`desk-mesure.mjs`, écran 1, 30 s) | **17,8 img/s**, 436 kbit/s ; aller-retour médiane 2 ms ; **entrée → image médiane 32 ms**, p95 49 ms, max 56 ms ; CPU de capture 8,4 % |

## Autre compositeur (Sway 1.x, Fedora 45)

Session Sway ouverte par GDM (`Type=wayland`) : refus **`wayland_session`** avant tout lancement
d'assistant (audit `channel.refused`, `desktop.close` : « refusée par l'agent : wayland_session »).

## Ubuntu 24.04 : GNOME 46 et KDE Plasma 5.27

| Vérification | Résultat |
|---|---|
| Paquet `.deb` arm64 (CI, `1dcbece`) | installé, `.desktop` livré, enrôlé |
| GNOME 46, session verrouillée (au redémarrage) | `session_locked` |
| GNOME 46, déverrouillée | saisie « ubuntu » dans l'éditeur ; indicateur de partage affiché |
| Plasma 5.27 avec le `.desktop` | flux et saisie (« plasma » dans Konsole) |
| Plasma 5.27 **sans** le `.desktop` (fichier retiré, session rouverte) | refus **`compositor_refused`** : « KWin n'annonce pas zkde_screencast_unstable_v1 à l'agent : fichier … absent ou pas encore pris en compte » — l'autorisation est bien nécessaire jusqu'à 6.7 |
| `.desktop` remis **pendant** la session ouverte | pris en compte en moins de 30 s (index KSycoca mis à jour par la session) : prise en main ouverte sans rouvrir la session. La documentation a été corrigée en conséquence (elle demandait de rouvrir la session) |

## Défauts relevés

| Défaut | Correction |
|---|---|
| **D1** — GNOME : la session se verrouille pendant la prise en main ; Mutter ferme sa session de partage, mais le flux PipeWire (reconnexion automatique) reste en attente : le technicien voit une image figée et ses entrées ne vont nulle part | `1dcbece` : l'assistant écoute le signal `Closed` de la session Mutter (et l'événement `closed` des flux KWin) et termine la capture ; flux PipeWire sans reconnexion. Rejoué sur Fedora avec un binaire de ce correctif **construit dans la VM** (même source) ; le `.deb` CI qui le contient a servi aux essais Ubuntu, sans rejouer ce cas précis |
| Revue de code du lot (avant recette) : écrans d'échelles différentes qui se recouvraient, pointeur GNOME en coordonnées logiques au lieu des pixels du flux, démarrage des flux en série (risque de dépasser les 20 s du service), signaux `PipeWireStreamAdded` étrangers comptés, `Budgie:GNOME` pris pour GNOME, cadence non plafonnée, entrées GNOME qui attendaient la réponse de Mutter | `fbf7ff7`, testé en CI et rejoué ici (paquets CI) |

## Ce qui n'est pas vérifié

| Point | Pourquoi |
|---|---|
| Console dans un navigateur | extension de pilotage non connectée (voir l'encadré) ; parcours joué par les clients de recette |
| Debian 12 / 13, Ubuntu 26.04, Rocky / AlmaLinux 9, Fedora 44 | non montés ; versions de GNOME et Plasma couvertes par la note d'étude (§5) : Mutter 40 à 51 sans contrôle de l'appelant, KWin 5.27 à 6.7 par `.desktop` (5.27 joué ici), 6.8 sans restriction (joué ici). PipeWire 0.3.65 (Debian 12) non joué |
| Plasma 6.0 à 6.7 | même mécanisme que 5.27 d'après les sources ; aucun poste |
| x86_64, machine réelle, GPU, HiDPI, échelles différentes | VM aarch64 sans 3D, écrans à l'échelle 1 ; l'assemblage à échelles différentes est vérifié par tests unitaires seulement |
| Arrêt du partage par le bouton de l'indicateur de GNOME | même signal `Closed` que le verrouillage (joué) ; bouton non cliqué |
| Écran de connexion (GDM, SDDM) | hors périmètre (`no_interactive_session`) |

## Remise en état

Pile `rmm-wayland` arrêtée (volumes conservés) ; la pile locale préexistante n'a pas été touchée (son
moteur Docker, OrbStack, s'est arrêté pendant la recette et a été relancé avec ses conteneurs). VM
Ubuntu : agent désinstallé, session GNOME X11 d'origine rétablie (`WaylandEnable=false`) ; les paquets
Plasma 5.27 y restent installés. VM Fedora conservée éteinte dans `~/rmm-vms/fedora`.
