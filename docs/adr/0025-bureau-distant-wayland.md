# ADR 0025 — Bureau distant Linux sous Wayland : GNOME (API de Mutter) et KDE Plasma (protocoles de KWin), sans dialogue

- **Statut** : accepté ; **remplace l'ADR 0009** (Wayland non supporté en v1)
- **Date** : 2026-12-01
- **Demande** : commanditaire, 2026-12-01 (« Il nous faut prendre en charge la partie GNOME / KDE avec
  Wayland »), qui vaut accord pour rouvrir l'ADR 0009. Ce n'est pas un non-objectif du CDC §2.2.
- **Exigences** : CDC lot 9 (« le support Wayland fait l'objet d'une décision explicite, dite
  publiquement »), §4.5 réserve 2, §9.3 point 3, §9.4 ; risque R3 ; mêmes garanties que le bureau X11
  (ADR 0010) : consentement du groupe, un seul encodage par session, aucun code transposé (§4.2).
- **Note d'étude** : [`docs/reference/wayland-gnome-kde.md`](../reference/wayland-gnome-kde.md)
  (Mutter 40 à 51, gnome-shell, gnome-remote-desktop, KWin 5.27 à 6.8, krdp, PipeWire 1.0 et 1.6,
  RustDesk ; sources `fichier:ligne`).

## Pourquoi rouvrir

GNOME n'a plus de session X11 sur Fedora 44 et 45 (ajoutées à la liste supportée), KDE Plasma non plus ;
Debian 12 et 13, Ubuntu 24.04 et 26.04, Rocky/Alma 9 ouvrent GNOME en Wayland par défaut. Avec l'ADR
0009, la prise en main d'un poste de bureau Linux récent demandait de changer de session : inacceptable
pour un RMM.

## Besoin qui décide

Un RMM doit dépanner un poste **sans personne devant** (mode de consentement `none` du groupe), en plus
des modes « demander » et « prévenir ». Toute voie qui exige un clic de l'utilisateur, à chaque session
**ou une première fois**, est donc écartée comme voie principale.

## Options

| Option | Verdict |
|---|---|
| **Portail `xdg-desktop-portal`** (ScreenCast + RemoteDesktop, la voie de RustDesk) | Écarté : `Start()` ouvre un dialogue ; la persistance (`persist_mode` 2, jeton de restauration à usage unique) suppose un **premier** clic et une chaîne de jetons par utilisateur ; RustDesk lui-même ne persiste que ScreenCast, le dialogue de RemoteDesktop revient à chaque session (note §6). Reste un repli possible pour d'autres compositeurs, non implémenté. |
| Capture seule, ou Xwayland | Écarté (ADR 0009) : pas un bureau distant ; Xwayland ne voit que les fenêtres X. |
| **GNOME : API D-Bus de Mutter** `org.gnome.Mutter.RemoteDesktop` + `org.gnome.Mutter.ScreenCast` (celles de gnome-remote-desktop) — **retenu** | Aucun contrôle de l'appelant de Mutter 40 à 51 (le `MetaDbusAccessChecker` de Mutter 48 ne garde que l'accessibilité, note §1.2) : il suffit d'être sur le bus de session de l'utilisateur. Aucun dialogue ; GNOME affiche son indicateur de partage (avec bouton d'arrêt) dans la barre du haut. |
| **KDE Plasma : protocoles Wayland de KWin** `zkde_screencast_unstable_v1` + `org_kde_kwin_fake_input` — **retenu** | De Plasma 5.27 à 6.7, réservés aux exécutables déclarés par un fichier `.desktop` (`X-KDE-Wayland-Interfaces`, chemin comparé au premier mot d'`Exec=`, note §3.1) : les paquets de l'agent le livrent. Depuis 6.8, seuls Flatpak et Snap sont restreints. `authenticate` n'ouvre aucun dialogue (§3.2). |
| KWin `ScreenShot2` (D-Bus) au lieu d'un flux | Écarté : une capture complète par image, sans dommages ; même autorisation `.desktop` jusqu'en 6.7. |
| wlroots (Sway…), Hyprland, autres | Hors périmètre : refus explicite conservé (`wayland_session`), avec un message qui dit que GNOME et KDE Plasma sont pris en charge. |

### PipeWire : chargé à l'exécution, ou protocole natif en Rust ?

L'image des deux compositeurs arrive par un **flux PipeWire**. Les binaires sont construits en croisé
(cargo-zigbuild, glibc 2.34, x86_64 et aarch64) sans bibliothèque du système, et doivent démarrer sur un
serveur sans PipeWire :

| Option | Verdict |
|---|---|
| Crate `pipewire` (liaisons générées, édition des liens avec libpipewire) | Écarté : en-têtes et bibliothèque requis à la construction ; dépendance dure du binaire. |
| Protocole natif de PipeWire réimplémenté en Rust | Écarté : consommer un flux, c'est implémenter côté client un *client-node* (mémoire partagée, activation par `eventfd`, zones d'E/S) ; coût et risque hors de proportion. |
| **`libpipewire-0.3.so.0` chargée par `dlopen`** (`libloading`) — **retenu** | Une vingtaine de fonctions de l'API publique (`pw_thread_loop_*`, `pw_context_*`, `pw_stream_*`) et quatre structures d'ABI stable depuis 0.3.40 (`pw_stream_events` v2, `spa_hook`, `spa_buffer`, `spa_data`), déclarées par nous d'après la note §4 ; les paramètres sont écrits au format SPA POD par notre code. Absente → refus typé `pipewire_unavailable`. La bibliothèque est présente sur tout poste GNOME ou Plasma en Wayland (le compositeur en dépend). |

Mémoire : le flux est demandé **sans modificateur** et avec `dataType` = MemFd | MemPtr : Mutter et KWin
envoient alors une image en mémoire partagée, lisible après `mmap` (pas de DMA-BUF, note §4.4). Formats
proposés : BGRx, BGRA, RGBx, RGBA (8 bits). D-Bus : `zbus` (Rust pur, déjà dans l'arbre par `ksni`).
Wayland : `wayland-client` 0.31 en Rust pur (sans libwayland), `wayland-protocols` (xdg-output),
`wayland-protocols-plasma` ; licences MIT.

## Test réel (2026-12-01, VM aarch64 QEMU/HVF sur Mac M5)

Spike jetable puis agent lui-même, lancé **comme l'assistant le serait** : processus hors de la session
graphique, sous le compte de l'utilisateur, avec la liste blanche d'environnement de la session
(`DBUS_SESSION_BUS_ADDRESS`, `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`, `XDG_CURRENT_DESKTOP`…), sans
dialogue à aucun moment.

| Poste | Résultat |
|---|---|
| Ubuntu 24.04.5, GNOME 46 (mutter 46.2), PipeWire 1.0.5 — spike Python (D-Bus + `pipewiresrc`) | Session RemoteDesktop + ScreenCast ouverte, nœud PipeWire lu, image 1280×800, pointeur déplacé et clic droit injectés ; indicateur de partage affiché. |
| Fedora 45, GNOME 51.1 (mutter 51.1), PipeWire 1.6.12 — spike puis **assistant de l'agent** | Mêmes résultats ; l'assistant démarre en 0,11 s, annonce l'écran, envoie les images (tuiles JPEG), et la saisie « bonjour wayland » arrive dans l'éditeur de texte. Session verrouillée : refus `session_locked` détecté avant toute ouverture. |
| Fedora 45, KDE Plasma 6.8.3 (KWin 6.8.3) — **assistant de l'agent** | Flux KWin créé, format BGRx 1280×800 négocié en mémoire partagée, démarrage en 0,38 s ; clic et saisie « bonjour kde » injectés dans Konsole. |

Recette de bout en bout (console, relais, modes de consentement, plusieurs écrans) :
[`docs/recette/wayland-gnome-kde.md`](../recette/wayland-gnome-kde.md).

## Décision

1. **Type de session** : toujours celui de logind (`TYPE=`), jamais `DISPLAY` (ADR 0009, point
   conservé). Session `wayland` → compositeur lu dans l'environnement de la session :
   `XDG_CURRENT_DESKTOP` (`GNOME`, `ubuntu:GNOME`, `KDE`…), sinon `XDG_SESSION_DESKTOP` /
   `DESKTOP_SESSION`. GNOME ou KDE → bureau distant ; autre → `wayland_session` (refus explicite).
2. **Consentement** : inchangé (ADR 0010) ; `zenity`, `kdialog` et `notify-send` s'affichent sous
   Wayland (environnement de la session transmis). Mode `none` : aucun dialogue, à aucun moment.
3. **Assistant** : même binaire, même contrat (`rmm-agent desktop-helper`, tubes, compte rendu de
   démarrage), même compte (celui de l'utilisateur) ; il choisit X11 ou Wayland d'après
   `XDG_SESSION_TYPE` que le service lui donne (logind).
   - **GNOME** : `DisplayConfig.GetCurrentState` (écrans logiques), `RemoteDesktop.CreateSession`,
     `ScreenCast.CreateSession` liée, `RecordMonitor` **par écran** (pointeur incrusté), `Start`,
     nœuds annoncés par `PipeWireStreamAdded`, position et taille de chaque écran lues dans
     `Parameters`. Entrées : `NotifyKeyboardKeycode` (codes `evdev`), `NotifyPointerMotionAbsolute`
     (dans le flux de l'écran visé), `NotifyPointerButton` (`BTN_*`), `NotifyPointerAxisDiscrete`.
     La session se ferme avec l'assistant (Mutter la ferme quand il quitte le bus ; `Stop` explicite).
   - **KDE** : `stream_output` par écran (`wl_output`, disposition logique par `zxdg_output_v1`),
     nœud annoncé par `created` ; entrées par `fake_input` version 4 (`pointer_motion_absolute` dans la
     disposition logique, `button`, `axis`, `keyboard_key`).
   - Images : un `pw_stream` par écran ; la dernière image reçue est gardée et copiée quand elle
     change (le compositeur n'envoie rien quand l'écran est immobile). Les écrans sont assemblés dans
     le repère commun (`rmm-desktop`) : choix d'un écran ou de tous, tuiles JPEG, mesures, `ping`.
4. **Écran verrouillé, GNOME** : gnome-shell ferme et refuse tout partage d'écran tant que la session
   est verrouillée (note §1.3). L'assistant interroge `org.gnome.ScreenSaver.GetActive` et refuse avec
   la cause **`session_locked`**. Si la session se verrouille **pendant** une prise en main (ou si
   l'utilisateur arrête le partage depuis l'indicateur), Mutter ferme la session (signal `Closed`) :
   l'assistant le voit et la prise en main se termine, au lieu d'une image figée (le flux PipeWire,
   sans reconnexion, s'arrête aussi). Sous KDE, KWin continue de partager l'écran de verrouillage
   (comme X11) ; un flux fermé par KWin termine de même la session. **L'agent ne déverrouille pas la session** (root le pourrait par
   `loginctl unlock-session`) : ce serait ouvrir la session de l'utilisateur à quiconque passe devant
   le poste ; décision réservée au commanditaire.
5. **Paquets** : `/usr/share/applications/rmm-agent-desktop.desktop` (`NoDisplay=true`,
   `Exec=/usr/bin/rmm-agent desktop-helper`, `X-KDE-Wayland-Interfaces=zkde_screencast_unstable_v1,org_kde_kwin_fake_input`).
   Aucune dépendance nouvelle des paquets : libpipewire est chargée si elle est là.
6. **Causes de refus** (protocole, console FR/EN) : `compositor_refused` (Mutter ou KWin refuse, ou
   interface privilégiée non annoncée : `.desktop` absent ou pas encore pris en compte),
   `pipewire_unavailable`, `session_locked`.
7. **Phrase publique** (`docs/exploitation/agent-linux.md` §4) :

   > **Le bureau distant de l'agent Linux fonctionne en session X11, et en session Wayland sous GNOME
   > et KDE Plasma**, sans dialogue en mode « aucun consentement ». Les autres bureaux Wayland (Sway,
   > Hyprland…) ne sont pas pris en charge : la prise en main est refusée avec un message explicite ;
   > une session X11 reste possible. Sous GNOME, une session verrouillée ne peut pas être prise en main.

## Conséquences

- Les postes GNOME et KDE en Wayland se prennent en main comme en X11, sans action de l'utilisateur.
- **API non garanties** : l'API de Mutter est privée (« aucune compatibilité promise ») mais stable de
  40 à 51 ; un contrôle d'appelant futur fermerait la voie (veille §4.8 à chaque version de GNOME).
  KDE annonce aller vers le *security context* : une restriction des clients non confinés reste
  possible. Dans les deux cas, le repli serait le portail (consentement une première fois).
- **KDE Plasma 5.27 à 6.7** : le `.desktop` est lu par KWin via l'index KSycoca, que la session met
  à jour quand le fichier apparaît (moins de 30 s en recette sur Plasma 5.27, session ouverte) ; à
  défaut, une nouvelle ouverture de session le reconstruit (dépannage utilisateur). Sans lui, KWin
  5.27 refuse bien l'agent (`compositor_refused`, recette). Plasma 6.8 et suivants ne sont pas
  concernés.
- Coût CPU : sans DMA-BUF, le compositeur recopie l'image GPU en mémoire à chaque trame ; acceptable
  pour l'assistance (même ordre que `GetImage` sous X11), à mesurer sur machine réelle (lot 4).
- Pas de prise en main de l'écran de connexion (GDM, SDDM) sous Wayland : `no_interactive_session`,
  comme en X11.
- Presse-papiers non relayé (Mutter `SelectionRead`/`SelectionWrite` le permettrait : suite possible).
- Écrans branchés ou retirés pendant une session : non suivis (écrans fixés à l'ouverture) ; un écran
  dont le flux s'arrête termine la session.
- Plusieurs écrans d'échelles différentes : l'assemblage « tous les écrans » place chaque image à sa
  position logique multipliée par la plus grande échelle, sans recouvrement (un écran d'échelle plus
  petite laisse une marge noire). Le pointeur part en pixels du flux vers Mutter (qui applique
  l'échelle), en position logique vers KWin (conversion par écran).
- Cadence demandée au compositeur : 30 images/s au plus ; les entrées GNOME partent sans attendre
  la réponse de Mutter (comme gnome-remote-desktop).

## Vérification en CI (`seve test`, sans compositeur)

Paramètres PipeWire (`EnumFormat`, `Buffers`) octet par octet, lecture du format négocié (valeurs et
choix, tronqué, autre type), conversion RGB → BGRA, ouverture sans libpipewire ou sans démon (erreur
typée, sans attente), choix des écrans Mutter et rectangle des flux, disposition logique KWin
(xdg-output, repli `wl_output`), sessions Mutter et KWin impossibles sans bus ni compositeur (refus
typés), choix du compositeur d'après l'environnement, traduction des boutons et des crans, position du
pointeur par écran (échelles différentes, hors écran), rejeu des entrées, refus `wayland_session` d'un
autre compositeur par la plateforme ; essais d'installation des paquets (présence puis retrait du
`.desktop`).
