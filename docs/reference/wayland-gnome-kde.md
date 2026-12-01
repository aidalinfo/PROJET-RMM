# Note d'étude : prise en main sans consentement sous Wayland (GNOME/Mutter, KDE/KWin, PipeWire)

- **Objet** : établir, sources à l'appui, comment un assistant de l'agent Linux (processus lancé par le
  service root sous le compte de l'utilisateur de la session, avec `DBUS_SESSION_BUS_ADDRESS`,
  `XDG_RUNTIME_DIR` et `WAYLAND_DISPLAY` de sa session, exécutable `/usr/bin/rmm-agent desktop-helper`)
  peut capturer l'écran et injecter clavier et souris dans une session **Wayland GNOME** ou **KDE
  Plasma**, **sans dialogue de consentement** (poste sans personne devant). Contexte : ADR 0009, qui
  refuse Wayland en v1 parce que le portail exige un consentement initial.
- **Règle N2 / CDC §4.2** : cette note décrit des mécanismes et des interfaces publiques (noms de
  méthodes D-Bus, de protocoles Wayland, de structures C d'ABI). **Aucun code de Mutter, KWin,
  gnome-remote-desktop, krdp, PipeWire ni RustDesk n'est repris.** Les déclarations C que l'agent écrira
  pour PipeWire seront rédigées par nous d'après la description d'ABI ci-dessous (en-têtes PipeWire sous
  licence MIT, `src/pipewire/stream.h:3`).
- **Déjà établi par un essai réel (non refait ici)** : Ubuntu 24.04, mutter 46.2 :
  `org.gnome.Mutter.RemoteDesktop.CreateSession`, puis `org.gnome.Mutter.ScreenCast.CreateSession`
  avec `remote-desktop-session-id`, `RecordMonitor(connector)`, `Start`, depuis un processus de
  l'utilisateur hors de sa session graphique (SSH + bus de session) : aucun dialogue, nœud PipeWire
  lisible, `NotifyPointerMotionAbsolute` et `NotifyPointerButton` injectent.

## Sources et versions lues

Toutes les sources ont été clonées en `--depth 1` sur le tag indiqué, le 01/12/2026, hors du dépôt.
Les lignes citées ont été relevées dans ces arbres, pas supposées.

| Projet (dépôt) | Tag | Commit | Licence |
|---|---|---|---|
| Mutter (gitlab.gnome.org/GNOME/mutter) | 40.10 | `915ab848e60b780c25bc44b57e7f86adf442a72d` | GPL-2.0+ |
| | 43.8 | `e943bc6d75e0777d4f07e66ed7e2a87245c75e61` | |
| | 46.2 | `02050414855b370dbf2b08a971c8b332f7b3c9f4` | |
| | 47.10 | `9bea38e3341bc2b0f1525b44619e5193bb7816dd` | |
| | 48.8 | `6145511b9b0f9b597b620d869855bfe61d045c96` | |
| | 49.8 | `b220e70ba6366cff828c6961e8a41a396d65aa47` | |
| | 50.6 | `1aff888481eda3c4a987332c466bf229a5561c7d` | |
| | 51.1 (la plus récente) | `9134e3a5869ce232bf95b77519005865747ba603` | |
| gnome-shell (gitlab.gnome.org/GNOME/gnome-shell) | 46.10 | `49fa85b2fead489d5c1ce50ecaf28a114c831f1e` | GPL-2.0+ |
| | 51.1 | `33da06854e229c256afd5872fedd83c28cbfa176` | |
| | 40.10, 43.9 | `js/ui/main.js` seul, lu en brut sur le tag | |
| gnome-remote-desktop (gitlab.gnome.org/GNOME/gnome-remote-desktop) | 46.5 | `3884b2fefe401d669e94930b5073f79b54f8558a` | GPL-2.0+ |
| | 51.1 | `06226107e50ccdb67b4139750fedd57b3aec9ef7` | |
| KWin (invent.kde.org/plasma/kwin) | v5.27.12 | `aa03cd7baac5f6a2659cb20ac22c4624639d1543` | GPL-2.0 |
| | v6.0.5 | `ca05d6232fa788849a4b8aa2012fc547accd9a9c` | |
| | v6.3.6 | `b8de4329447824b1b1e7a36b3a57acfd069f1423` | |
| | v6.8.4 (la plus récente) | `0fc378024a1bc85c6105a347cba626e2e9051bb6` | |
| | v6.1.5, v6.2.5, v6.4.6, v6.5.6, v6.6.7, v6.7.6, v6.7.90, v6.8.0 | fichiers isolés lus en brut sur le tag (`src/wayland_server.cpp`, `src/plugins/screenshot/screenshotdbusinterface2.cpp`, `src/plugins/eis/eisbackend.cpp`) | |
| KService (invent.kde.org/frameworks/kservice) | v6.0.0 | `src/services/kapplicationtrader.cpp` lu en brut | LGPL |
| krdp (invent.kde.org/plasma/krdp) | v6.0.90 (premier tag) | `b609ddbbd2eab866c1b1b28ecf5c250070428013` | LGPL |
| | v6.8.4 | `19ca5f2ee1f400c28de630dc82a94b58dd4687e6` | |
| PipeWire (gitlab.freedesktop.org/pipewire/pipewire) | 1.0.9 | `467fd4a02e37f93a8d27448eef548e247f020466` | MIT |
| | 1.6.12 (la plus récente) | `d3069f761fe7d6e54980d55d59de22ce8cdf6bb4` | |
| RustDesk (github.com/rustdesk/rustdesk) | branche par défaut | `e78e6ab0eeff817f3d429bb238ca72c8975c8210` | AGPL-3.0 |

Préfixes de citation : `M<v>/` = racine de Mutter au tag `<v>` (ex. `M46/` pour 46.2, `M51/` pour
51.1) ; `GS<v>/` = gnome-shell ; `GRD<v>/` = gnome-remote-desktop ; `K<v>/` = KWin ; `PW/` = PipeWire
1.6.12 (`PW1.0/` pour 1.0.9) ; `SPA/` = `PW/spa/include/spa/`.

Sources **non lues** : PipeWire 0.3.65 (Debian 12) et Mutter 40.9 exact (Rocky 9 : lu 40.10, même
branche), Plasma 5.27.5/5.27.11 exacts (lu 5.27.12). Le comportement de KWin face à l'écran verrouillé
et l'indicateur de partage de Plasma pour une capture par `zkde_screencast_unstable_v1` n'ont **pas**
été étudiés (voir « Risques »).

## 1. Mutter : interfaces D-Bus et contrôle d'accès

### 1.1 Interfaces

Les fichiers XML sont dans `data/dbus-interfaces/` depuis 43 (en 40 : `src/org.gnome.Mutter.*.xml`).
Les deux en-têtes disent : « API privée, non destinée à un usage hors du système intégré qui utilise
libmutter ; aucune compatibilité entre versions n'est promise » (`M46/data/dbus-interfaces/org.gnome.Mutter.RemoteDesktop.xml:6-13`,
`…ScreenCast.xml:6-13`). En pratique, les constantes de version publiées sont **stables sur toute la
plage étudiée** : `Version` de RemoteDesktop = 1 (`M46/src/backends/meta-remote-desktop.c:41`,
`M51/…:41`) et de ScreenCast = 4 (`M46/src/backends/meta-screen-cast.c:43`, `M51/…:41`), identiques de
40.10 à 51.1.

Bus : session ; noms `org.gnome.Mutter.RemoteDesktop` (`/org/gnome/Mutter/RemoteDesktop`) et
`org.gnome.Mutter.ScreenCast` (`/org/gnome/Mutter/ScreenCast`).

**`org.gnome.Mutter.RemoteDesktop`** (`M46/data/dbus-interfaces/org.gnome.Mutter.RemoteDesktop.xml`)

| Membre | Signature | Ligne (46.2) | Remarques |
|---|---|---|---|
| `CreateSession` | `() → o` | :20-22 | chemin de l'objet session |
| `SupportedDeviceTypes` (propriété) | `u` | :33 | masque : 1 clavier, 2 pointeur, 4 tactile (:24-32) |
| `Version` (propriété) | `i` | :39 | 1 |

**`org.gnome.Mutter.RemoteDesktop.Session`**

| Membre | Signature | Ligne (46.2) | Remarques |
|---|---|---|---|
| `SessionId` (propriété) | `s` | :56 | à passer à ScreenCast `CreateSession` |
| `Start`, `Stop` | `()` | :63, :70 | |
| `Closed` (signal) | `()` | :80 | |
| `NotifyKeyboardKeycode` | `(u keycode, b state)` | :87-90 | code evdev (le code est passé tel quel au clavier virtuel, `M51/src/backends/meta-remote-desktop-session.c:511-545`) |
| `NotifyKeyboardKeysym` | `(u keysym, b state)` | :97-100 | keysym XKB |
| `NotifyPointerButton` | `(i button, b state)` | :107-110 | code bouton evdev (`BTN_LEFT` = 0x110…), converti par `meta_evdev_button_to_clutter` (`M51/…-session.c:603`) |
| `NotifyPointerAxis` | `(d dx, d dy, u flags)` | :143-147 | défilement continu ; 10.0 = un cran ; drapeaux 1 fin, 2 molette, 4 doigt, 8 continu (:112-142) |
| `NotifyPointerAxisDiscrete` | `(u axis, i steps)` | :154-157 | |
| `NotifyPointerMotionRelative` | `(d dx, d dy)` | :164-167 | |
| `NotifyPointerMotionAbsolute` | `(s stream, d x, d y)` | :174-178 | `stream` = chemin d'objet du flux ScreenCast ; refus « Unknown stream » si le flux n'appartient pas à la session de capture liée (`M51/…-session.c:808-823`) ; coordonnées dans le repère du flux |
| `NotifyTouchDown/Motion/Up` | | :185-211 | |
| `EnableClipboard` | `(a{sv} options)` | :235-237 | option `mime-types` (`as`) (:212-234) |
| `DisableClipboard` | `()` | :250 | |
| `SetSelection` | `(a{sv})` | :267-269 | |
| `SelectionWrite` | `(u serial) → h fd` | :279-283 | |
| `SelectionWriteDone` | `(u serial, b success)` | :294-297 | |
| `SelectionRead` | `(s mime_type) → h fd` | :308-312 | |
| `SelectionOwnerChanged` (signal) | `(a{sv})` | :330-332 | émis **à destination du seul pair** créateur (`M51/…-session.c:1061`) |
| `SelectionTransfer` (signal) | `(s mime_type, u serial)` | :343-346 | idem (`M51/…-session.c:1080`) |
| `CapsLockState`, `NumLockState` (propriétés) | `b` | :348-349 | |
| `ConnectToEIS` | `(a{sv}) → h fd` | :360-364 | **absent de 40.10 et 43.8**, présent à partir de 46 ; option `device-types` (:350-359) |
| `KeymapCapabilities`, `CurrentKeymap`, `SetKeymap`, `SetKeymapLayoutIndex` | | — | **nouveaux en 50** (présents en 50.6 et 51.1, absents en 49.8) |

Toutes les méthodes `Notify*` vérifient que la session est démarrée et que l'appelant est le créateur
(`meta_remote_desktop_session_check_can_notify`, `M51/…-session.c:419-439`).

**`org.gnome.Mutter.ScreenCast`** (`M46/data/dbus-interfaces/org.gnome.Mutter.ScreenCast.xml`)

| Membre | Signature | Ligne (46.2) | Remarques |
|---|---|---|---|
| `CreateSession` | `(a{sv} properties) → o` | :31-34 | `remote-desktop-session-id` (`s`) : la capture est alors démarrée et arrêtée par la session RemoteDesktop ; `disable-animations` (`b`, API ≥ 3) (:16-30) |
| `Version` (propriété) | `i` | :40 | 4 |
| Session `Start`, `Stop`, `Closed` | | :55, :62, :69 | |
| `RecordMonitor` | `(s connector, a{sv}) → o` | :93-97 | `cursor-mode` `u` : 0 caché, 1 incrusté, 2 métadonnée (:79-92) ; `is-recording` `b` (API ≥ 4). Connecteur vide = **moniteur principal** (`M46/src/backends/meta-screen-cast-session.c:456-457`, idem 40.10 `:339`, 51.1 `:465`) |
| `RecordWindow` | `(a{sv}) → o` | :117-120 | |
| `RecordArea` | `(i x, i y, i w, i h, a{sv}) → o` | :149-156 | |
| `RecordVirtual` | `(a{sv}) → o` | :182-185 | moniteur virtuel ; `is-platform` (API ≥ 3) ; en 51.1 seulement : `modes` (`aa{sv}`) (`M51/…/ScreenCast.xml`, ajout repéré par diff) |
| Stream `Start`, `Stop` | | :200, :208 | |
| `PipeWireStreamAdded` (signal du flux) | `(u node_id)` | :217-220 | identifiant du nœud PipeWire |
| `Parameters` (propriété du flux) | `a{sv}` | :236 | `position` `(ii)`, `size` `(ii)`, `output-name` `s` (:222-235) |

Les membres ont été listés pour chaque tag : RemoteDesktop et ScreenCast sont identiques de 40.10 à
51.1, aux exceptions près de `ConnectToEIS` (≥ 46), des quatre membres de disposition clavier (≥ 50)
et de l'option `modes` (51). **Les `Notify*` utiles à l'agent existent dans toutes les versions.**
Pour connaître les connecteurs, RustDesk interroge `org.gnome.Mutter.DisplayConfig.GetCurrentState`
(`libs/scrap/src/wayland/display.rs:151-155`).

### 1.2 Point critique : contrôle d'accès sur l'appelant

**Réponse : dans aucune des versions lues (40.10, 43.8, 46.2, 47.10, 48.8, 49.8, 50.6, 51.1), Mutter ne
contrôle l'identité de l'appelant de `RemoteDesktop.CreateSession` ni de `ScreenCast.CreateSession`.**
N'importe quel client du bus de session de l'utilisateur peut ouvrir une session, sans dialogue.

Ce qui existe, et ce que ça couvre :

1. **`MetaDbusAccessChecker`, introduit en Mutter 48** (absent de 47.10, présent dans 48.8 à 51.1 :
   `M48/src/backends/meta-dbus-access-checker.c`). C'est une liste de **noms de bus** autorisés ; un
   appelant est accepté si son nom unique est le propriétaire actuel d'un nom autorisé, ou si Mutter
   tourne en « unsafe mode » (`M51/src/backends/meta-dbus-access-checker.c:191-212`, test du mode à
   `:197`). **Son seul utilisateur est le gestionnaire d'accessibilité** `org.freedesktop.a11y.Manager`
   (`M51/src/backends/meta-a11y-manager.c:231`), qui n'autorise que `org.gnome.Orca.KeyboardMonitor`
   (`M48/…/meta-a11y-manager.c:337-339`, `M51/…:409-411`). La recherche de tous les appels
   (`access_checker`) dans `src/` ne trouve aucun usage dans RemoteDesktop ni ScreenCast.
2. **« Unsafe mode »** : option cachée `--unsafe-mode` de Mutter (`M51/src/core/meta-context-main.c:389-391`),
   activable aussi depuis Looking Glass de gnome-shell (`GS51/js/ui/lookingGlass.js:1237-1248`). Elle
   lève les listes d'autorisation (celle de Mutter ci-dessus et le `DBusSenderChecker` de gnome-shell,
   `GS51/js/misc/util.js:399-401`). **Inutile ici**, puisque RemoteDesktop/ScreenCast ne sont pas
   filtrés.
3. **Le `DBusSenderChecker` de gnome-shell** ne protège que les interfaces de gnome-shell
   (`org.gnome.Shell.Screenshot`, `Introspect`, dialogues d'accès, `org.gnome.Shell` :
   `GS46/js/ui/screenshot.js:2429`, `GS46/js/misc/introspect.js:51`, `GS46/js/ui/accessDialog.js:142`,
   `GS46/js/ui/shellDBus.js:26`), pas celles de Mutter.
4. **Contrôle par session** : une fois créée, une session n'accepte d'appels que de son créateur
   (comparaison du nom unique de l'appelant avec `peer_name` : `M40/src/backends/meta-remote-desktop-session.c:315-318`,
   `M46/…:577-580`, `M51/…:411-414` ; ScreenCast : `M40/src/backends/meta-screen-cast-session.c:204`,
   `M46/…:259`, `M51/…:268`). Un tiers ne peut donc pas piloter la session d'un autre client.
5. **Inhibition (écran verrouillé)** : voir 1.3. C'est la seule restriction effective pour l'agent.

Aucun fichier de politique D-Bus (`busconfig`) n'est livré par Mutter ni gnome-shell (recherche dans
les arbres 46.2 et 51.1). Il n'y a donc **rien à configurer** pour autoriser un service tiers : il suffit
d'être un client du bus de session de l'utilisateur (même UID, adresse du bus).

`gnome-remote-desktop` n'est pas autorisé autrement : il appelle les mêmes méthodes sur le bus de
session (section 2).

### 1.3 Écran verrouillé, déconnexion de l'appelant, indicateur

**Écran verrouillé : les sessions sont fermées et la création est refusée.** gnome-shell inhibe
l'accès distant dès que le mode de session n'a pas `allowScreencast` :
`GS46/js/ui/main.js:131-139`, `GS51/js/ui/main.js:138-146`, identique en 40.10 (`main.js:140-144`) et
43.9 (`main.js:134-138`). Le mode `unlock-dialog` (écran de verrouillage) n'a pas `allowScreencast`
(valeur par défaut `false` de `restrictive`, `GS51/js/ui/sessionMode.js:22-31` et `:67-79`) ; seul le
mode `user` l'a (`:81-86`). Côté Mutter, l'inhibition **ferme toutes les sessions en cours**
(`M51/src/backends/meta-dbus-session-manager.c:491-511`, commentaire de
`meta-remote-access-controller.c:145-151`) et `CreateSession` répond « Session creation inhibited »
(`M51/…/meta-dbus-session-manager.c:406-411` ; `M46/…:355` ; en 40.10/43.8 :
`meta-remote-desktop.c:152`, `meta-screen-cast.c:190`). Exception : Mutter en mode *headless*
(session distante de gnome-remote-desktop), non inhibé (`!global.backend.is_headless()`, `GS51/js/ui/main.js:139`).
gnome-shell déverrouille sur le signal `Unlock` de la session logind (`GS46/js/ui/screenShield.js:151-152`,
`GS51/…:155-156`), signal que root peut provoquer (`loginctl unlock-session`). C'est une **décision de
sécurité à prendre**, pas un mécanisme à glisser : cela déverrouille la session de l'utilisateur sans
mot de passe.

**Déconnexion de l'appelant** : Mutter surveille le nom unique du créateur sur le bus ; quand il
disparaît, il journalise « D-Bus client with active sessions vanished » et **ferme toutes ses
sessions** (`M51/src/backends/meta-dbus-session-watcher.c:93-104` puis `:61-75` ; `M46/…:92-98` et
`:74` ; `M40/…:102-108`). Si l'assistant meurt ou perd sa connexion au bus, la capture s'arrête ; il n'y
a pas de session orpheline. La fermeture de la session graphique ferme le bus et donc tout.

**Indicateur visible** : chaque session ScreenCast et RemoteDesktop crée une « poignée d'accès
distant » notifiée à gnome-shell (`M46/src/backends/meta-screen-cast-session.c:132`,
`M46/src/backends/meta-remote-desktop-session.c:286`). gnome-shell affiche :
- si la capture n'est **pas** marquée `is-recording` : l'indicateur **« partage d'écran »** dans la
  barre du haut (icône `screen-shared-symbolic` + bouton d'arrêt), `GS46/js/ui/status/remoteAccess.js:140-199` ;
  **un clic arrête toutes les sessions** (`_stopSharing` → `handle.stop()`, `:197-199`). L'indicateur
  reste visible au moins 5 s (`MIN_SHARED_INDICATOR_VISIBLE_TIME_US`, `GS51/…/remoteAccess.js:12`) ;
- si `is-recording` est vrai : l'icône d'enregistrement `media-record-symbolic` des réglages rapides
  (`GS46/…/remoteAccess.js:18-49`).
L'utilisateur présent voit donc toujours qu'une prise en main est en cours et peut l'interrompre. Il
n'existe pas d'option pour masquer l'indicateur.

## 2. gnome-remote-desktop

Séquence (46.5, `GRD46/src/grd-session.c`), identique en 51.1 aux numéros de ligne près :

1. `RemoteDesktop.CreateSession` sur le proxy du bus de session (`:1532` ; 51.1 `:1808`), puis proxy de
   l'objet session (`:1494-1545`).
2. `ConnectToEIS` avec des options vides **avant** `Start` (`:1472` ; 51.1 `:1746`) ; l'injection passe
   par libei (`ei_new_sender`, nom « gnome-remote-desktop », `:1376-1377`), pas par les `Notify*`.
3. `ScreenCast.CreateSession` avec `remote-desktop-session-id` = `SessionId` et
   `disable-animations` = vrai (`:1404-1423` ; 51.1 `:1700-1708`).
4. `RecordMonitor` avec `cursor-mode` (`:358-360` ; 51.1 `:421-423`) ou `RecordVirtual` avec
   `is-platform` (`:388-392` ; 51.1 `:451-455`).
5. `RemoteDesktop.Session.Start` (`:872`) ; démarrage des flux (`:254`).

Autorisation : **aucune** côté Mutter (1.2). Le service est un service utilisateur ; le mode
« connexion à distance » (système) passe par GDM et le bus système (`GRD46/src/grd-daemon-system.c:1186-1204`),
hors sujet ici.

Négociation PipeWire (VNC, `GRD46/src/grd-vnc-pipewire-stream.c`) :
- `EnumFormat` : format **BGRx** seul (`:244`), taille en plage 1×1 → INT32_MAX×INT32_MAX (ou fixe
  pour un moniteur virtuel), `framerate` 0/1, `maxFramerate` en plage 1/1 → 30/1 (`:180-230`).
- Si un fil EGL est disponible : un premier `EnumFormat` **avec** la propriété `modifier`
  (MANDATORY | DONT_FIXATE, choix énuméré terminé par `DRM_FORMAT_MOD_INVALID`), puis un second
  **sans** modifier en repli (`:250-297`).
- `Buffers` : `dataType` = MemFd, plus DmaBuf si EGL (`:379-387`).
- Lecture MemFd : `mmap` en lecture seule de `maxsize + mapoffset`, données à `mapoffset`, pas de ligne
  `chunk->stride` (`:678-697`).
- Connexion : `pw_stream_connect(INPUT, node_id, RT_PROCESS | AUTOCONNECT)` (`:926-930`) ; contexte
  et cœur PipeWire propres (`pw_context_new`, `pw_context_connect`, `:982-999`).
- RDP (`grd-rdp-pipewire-stream.c`) : même schéma (`:270-299`, `:456-464`, `:1018-1022`). 51.1 :
  `grd-vnc-pipewire-stream.c:339-392`, `:479-489`, `:1116`.

## 3. KWin (Plasma 5.27, 6.0 → 6.8)

### 3.1 Interfaces Wayland privilégiées : `X-KDE-Wayland-Interfaces`

**KWin 5.27 à 6.7** : `KWinDisplay::allowInterface` (`K6.0.5/src/wayland_server.cpp:136-184`)
n'annonce une interface de la liste noire qu'aux clients autorisés. Liste noire en 6.0.5 (`:118-126`) :
`org_kde_kwin_remote_access_manager`, `org_kde_plasma_window_management`, **`org_kde_kwin_fake_input`**,
`org_kde_kwin_keystate`, **`zkde_screencast_unstable_v1`**, `org_kde_plasma_activation_feedback`,
`kde_lockscreen_overlay_v1` (même principe : `K5.27.12/…:140-145`, `K6.3.6/…:129-133`, v6.7.6 `:138-141`).

Décision pour une interface restreinte :
1. Les clients du processus KWin lui-même passent (`:142-144`).
2. Chemin d'exécutable vide → refus (`:158-161`). Le chemin est **la cible du lien `/proc/<pid>/exe`**,
   le pid étant celui du pair de la socket Wayland (`wl_client_get_credentials`,
   `K6.3.6/src/wayland/clientconnection.cpp:56-57`, `K6.0.5/src/utils/executable_path_proc.cpp:11-14`).
3. Variable `KWIN_WAYLAND_NO_PERMISSION_CHECKS=1` dans l'environnement **de KWin** → tout passe (`:163`).
4. Sinon, KWin cherche la liste `X-KDE-Wayland-Interfaces` (`:165-179`) :
   - client d'un contexte de sécurité (Flatpak…) : par l'identifiant d'application (`:112-113`) ;
   - sinon : `fetchProcessServiceField` (`K6.0.5/src/utils/serviceutils.h:29-51`) parcourt **toutes les
     applications** connues de KSycoca (`KApplicationTrader::query`) et retient la première dont le
     **premier mot de `Exec=`**, résolu en chemin canonique (`QFileInfo::canonicalFilePath`, liens
     symboliques résolus), **est égal** au chemin de `/proc/<pid>/exe` (`:33-39`). Les arguments de
     `Exec=` sont ignorés. Il lit alors la clé `X-KDE-Wayland-Interfaces` (liste séparée par des
     virgules, `:26`, `:46`).
   - KApplicationTrader n'exclut que les entrées non affichées dans le bureau courant
     (`OnlyShowIn`/`NotShowIn`, `kservice v6.0.0 src/services/kapplicationtrader.cpp:48-68`) ;
     `NoDisplay=true` n'exclut pas (krdp l'utilise, 3.4). Les fichiers sont ceux de l'index KSycoca,
     c'est-à-dire les répertoires `applications/` de `XDG_DATA_DIRS` (`/usr/share/applications`, …) et de
     `XDG_DATA_HOME` (`~/.local/share/applications`). Le message du commit qui a retiré ce mécanisme
     confirme que « les fichiers .desktop peuvent être modifiés ou remplacés par l'utilisateur » (ci-dessous).
   - La liste est mise en cache par client (`:165-169`) : elle est lue à la connexion du client.

Conséquence pour l'agent : un fichier `/usr/share/applications/<id>.desktop` avec
`Exec=/usr/bin/rmm-agent desktop-helper` (seul `/usr/bin/rmm-agent` compte) et
`X-KDE-Wayland-Interfaces=org_kde_kwin_fake_input,zkde_screencast_unstable_v1` (ce que fait krdp, 3.4)
suffit à obtenir les deux interfaces, **sans dialogue**.

**KWin 6.8 (changement majeur)** : commits `f9bf0ee6b1e65cf9bad5a3d38ea417d264a33b55` « Skip announcing
restricted interfaces only to sandboxed clients » et `97b5274a4f45dc5801da15231a9dfd7c682298c2`
« Determine whether a client is sandboxed depending on cgroup » (Vlad Zahorodnii, 2026-06-18, présents
dès v6.7.90 ; absents de v6.7.6). Désormais (`K6.8.4/src/wayland_server.cpp:132-165`) une interface
restreinte (liste `:132-140`, qui garde `org_kde_kwin_fake_input` et `zkde_screencast_unstable_v1` et
ajoute `wp_security_context_manager_v1`, `ext_data_control_manager_v1`) est refusée **seulement aux
clients en bac à sable** (`:160-162`) ; tous les autres clients l'obtiennent. Un client est « en bac à
sable » si, d'après systemd, il est dans la tranche utilisateur `app.slice` **et** son unité commence
par `app-flatpak-` ou `snap.` (`K6.8.4/src/wayland/clientconnection.cpp:31-57`, `:98`). Le message de
commit justifie : la vérification par fichier .desktop est une « pseudo-sécurité » et coûte cher ; la
voie d'avenir est le protocole *security context*. Le fichier `.desktop` n'est plus lu (aucune
occurrence de `X-KDE-Wayland-Interfaces` dans `K6.8.4/src`).

Versions (fichier `src/wayland_server.cpp` lu sur chaque tag) : vérification par `.desktop` présente en
v6.1.5, v6.2.5, v6.3.6, v6.4.6, v6.5.6, v6.6.7, v6.7.6 ; remplacée par la vérification de bac à sable en
v6.7.90, v6.8.0, v6.8.4.

### 3.2 `org_kde_kwin_fake_input` : `authenticate` n'ouvre aucun dialogue

La requête `authenticate(application, reason)` **marque simplement le périphérique comme
authentifié**, avec le commentaire « TODO: make secure » (`K6.0.5/src/backends/fakeinput/fakeinputbackend.cpp:88-95`,
`K6.8.4/…:118-124`). Tous les événements sont ignorés tant que `authenticate` n'a pas été envoyé
(`K6.0.5/…:100`, `:112`, … ; ex. mouvement absolu `:214-223`, touche `:225-229`). Version annoncée de
l'interface : 4 en 5.27 (`K5.27.12/src/wayland/fakeinput_interface.cpp:18`), 5 en 6.0 (`K6.0.5/…:16`),
6 en 6.8 (`K6.8.4/…:26`, ajout de `keyboard_keysym`, `:58`). Le seul verrou est donc l'annonce de
l'interface (3.1).

### 3.3 Interfaces D-Bus restreintes et EIS

- **`X-KDE-DBUS-Restricted-Interfaces`** (`K6.0.5/src/utils/serviceutils.h:27`) : KWin retrouve le pid de
  l'appelant (`servicePid`), puis le `.desktop` par `/proc/<pid>/exe` comme ci-dessus
  (`fetchRestrictedDBusInterfacesFromPid`, `:67-71`). Seul utilisateur trouvé :
  `org.kde.KWin.ScreenShot2` (`K6.0.5/src/plugins/screenshot/screenshotdbusinterface2.cpp:331-356`,
  contournable par `KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1` dans l'environnement de KWin, `:337`).
  Vérification présente jusqu'en v6.7.6, **retirée en v6.8.0** (`fetchRestrictedDBusInterfacesFromPid`
  absent de `screenshotdbusinterface2.cpp` v6.8.0 ; en 6.8.4 le pid ne sert plus qu'à
  `determineCallerPid`, `K6.8.4/…:229-240`).
- **EIS de KWin** (`org.kde.KWin.EIS.RemoteDesktop`, objet `/org/kde/KWin/EIS/RemoteDesktop` sur le
  service `org.kde.KWin`) : greffon apparu en **v6.1.0** (absent de v6.0.5). Méthode
  `connectToEIS(int capabilities) → (fd, int cookie)` (1 clavier, 2 pointeur, 4 tactile) et
  `disconnect(cookie)` (`K6.3.6/src/plugins/eis/eisbackend.cpp:70`, `:80-114` ; `K6.8.4/…:102`,
  `:112-149`). **Aucun contrôle d'appelant** dans ces fonctions ni par `X-KDE-DBUS-Restricted-Interfaces`
  (aucun appel de `fetchRestricted…` dans `src/plugins/eis/`). Le contexte est fermé quand le nom de bus
  de l'appelant disparaît (`m_serviceWatcher->addWatchedService`, `:102` / `:137`). Le client doit parler
  le protocole EIS (bibliothèque libei). Le `kwin_eis_prompter` de 6.8 (`K6.8.4/src/plugins/eis/eisprompter.cpp`)
  concerne Xwayland, pas ce chemin D-Bus.

### 3.4 Capture : `zkde_screencast_unstable_v1`

Requêtes `stream_output`, `stream_window`, `stream_virtual_output(_with_description)`, `stream_region` ;
réponse `created(node_id)` ou `failed(error)` sur l'objet flux (`K6.8.4/src/wayland/screencast_v1.cpp:57-64`,
`:102-137`) ; version 6 en 6.8.4 (`:19`). Négociation PipeWire (`src/plugins/screencast/screencaststream.cpp`) :
KWin est pilote et alloue (`PW_STREAM_FLAG_DRIVER | ALLOC_BUFFERS`, `K6.0.5/…:438-440`) ; il propose
un `EnumFormat` avec modificateurs (si DmaBuf possible) puis un `EnumFormat` **sans modificateur**
(`buildFormats`, `:743-761`), taille **fixe** (rectangle, `:773`), et pour BGRA un choix BGRA/BGRx
(`:782-784`). Si le format retenu par le client n'a **pas** de propriété `modifier`, KWin oublie DmaBuf
(`m_dmabufParams.reset()`, `:206-208`) et annonce `Buffers.dataType = MemFd` (`:116`, `:122-127`).
Même logique en 6.8.4 (`:156`, `:175-186`, `:249`, `:780-817`).

### 3.5 krdp

- Fichier `.desktop` : `Exec=@CMAKE_INSTALL_PREFIX@/bin/krdpserver` et
  `X-KDE-Wayland-Interfaces=org_kde_kwin_fake_input,zkde_screencast_unstable_v1`
  (`krdp v6.0.90 server/org.kde.krdp.desktop.cmake:6`, `:123` ; v6.8.4
  `server/org.kde.krdpserver.desktop.cmake:6`, `:9` `NoDisplay=true`, `:148`). C'est exactement le
  mécanisme 3.1.
- Deux voies : **portail** par défaut (`PortalSession`, `persist_mode` 2 et jeton de restauration
  conservé dans la configuration, `krdp v6.8.4 src/PortalSession.cpp:172-190`, `:229`, `:247`), ou
  **protocoles Plasma** avec l'option `--plasma` (`server/main.cpp:76`, `:149` ;
  `server/SessionController.cpp:271-279`). En voie Plasma : capture par `zkde_screencast`
  (`createOutputStream`, `createWorkspaceStream`, `createVirtualMonitorStream`,
  `src/PlasmaScreencastV1Session.cpp:75-84`) ; injection par `org_kde_kwin_fake_input` en 6.0.90
  (`src/PlasmaScreencastV1Session.cpp:27-31`, `:180`), puis par **EIS de KWin**
  (`connectToEIS` avec 7 = clavier | pointeur | tactile) en 6.8.4 (`:37-56`).
- Service systemd utilisateur `app-org.kde.krdpserver.service` (`server/app-org.kde.krdpserver.service.in:10`).

## 4. PipeWire : consommer un flux vidéo par `pw_stream` sans en-têtes au build

### 4.1 Séquence d'appels (client « entrée »)

1. `pw_init(int *argc, char ***argv)` (`PW/src/pipewire/pipewire.h:56`), une fois.
2. Boucle : `pw_thread_loop_new(name, props)` (`PW/src/pipewire/thread-loop.h:99`),
   `pw_thread_loop_get_loop` (`:116`), `pw_thread_loop_start` (`:119`), et `pw_thread_loop_lock/unlock`
   (`:125`, `:128`) autour de chaque appel fait hors du fil de la boucle ; ou bien `pw_main_loop_new`,
   `pw_main_loop_get_loop`, `pw_main_loop_run`, `pw_main_loop_quit` (`PW/src/pipewire/main-loop.h:38`, `:47`, `:56`, `:59`).
3. Propriétés : `pw_properties_new(key, value, …, NULL)` (`PW/src/pipewire/properties.h:40`) avec
   `media.type` = `Video`, `media.category` = `Capture`, `media.role` = `Screen` (clés
   `PW_KEY_MEDIA_TYPE/CATEGORY/ROLE`, `PW/src/pipewire/keys.h:343-347`) ; pour cibler le nœud :
   `target.object` (`:384`) = numéro de série ou nom du nœud.
4. `pw_stream_new_simple(loop, name, props, &events, data)` (`PW/src/pipewire/stream.h:513-518`) — la
   bibliothèque garde l'écouteur ; ou `pw_context_new` + `pw_context_connect` + `pw_stream_new(core, …)`
   (`:508-511`) + `pw_stream_add_listener(stream, &hook, &events, data)` (`:523-526`), auquel cas la
   `spa_hook` appartient à l'appelant et doit vivre aussi longtemps que le flux.
5. `pw_stream_connect(stream, PW_DIRECTION_INPUT (=0), target_id, flags, params, n_params)`
   (`:546-562`). `target_id` : la documentation recommande `PW_ID_ANY` (0xffffffff,
   `PW/src/pipewire/core.h:60`) et `target.object`, l'usage de l'identifiant de nœud étant **déprécié**
   (`:548-556`) mais encore pratiqué (gnome-remote-desktop 46.5 et 51.1 passent `node_id`). Drapeaux
   utiles : `AUTOCONNECT` (1<<0), **`MAP_BUFFERS`** (1<<2 : la bibliothèque `mmap` les MemFd et remplit
   `spa_data.data`), `RT_PROCESS` (1<<4) (`:464-473`). Ne **pas** mettre `DRIVER` ni
   `ALLOC_BUFFERS` : c'est le compositeur qui pilote et alloue.
6. Évènements : `state_changed` (erreur, flux), `param_changed(id, pod)` : pour `id` = Format (4),
   lire le format retenu ; répondre éventuellement par `pw_stream_update_params` avec un `Buffers` ;
   `process` : `pw_stream_dequeue_buffer` (`:616`), lire, `pw_stream_queue_buffer` (`:619`).
7. Fin : `pw_stream_disconnect` (`:570`), `pw_stream_destroy` (`:521`), arrêt et destruction de la
   boucle, `pw_deinit` (`pipewire.h:58`).

Noms de bibliothèque : `libpipewire-0.3.so.0` (les fonctions SPA citées ci-dessous sont des fonctions
**en ligne** dans les en-têtes, absentes de la bibliothèque : les POD doivent être construits et lus par
notre code).

### 4.2 Disposition binaire (identique en 1.0.9 et 1.6.12)

| Structure | Champs, dans l'ordre | Source 1.6.12 (1.0.9) |
|---|---|---|
| `spa_list` | `next*`, `prev*` | `SPA/utils/list.h:32-35` |
| `spa_callbacks` | `const void *funcs`, `void *data` | `SPA/utils/hook.h:118-121` |
| `spa_hook` | `spa_list link`, `spa_callbacks cb`, `void (*removed)(spa_hook*)`, `void *priv` (6 mots machine) | `SPA/utils/hook.h:416-423` (`PW1.0 …:341-348`) |
| `pw_stream_events` | `uint32_t version` (= 2) puis pointeurs : `destroy`, `state_changed(data, old, new, const char *error)`, `control_info`, `io_changed`, `param_changed(data, uint32_t id, const spa_pod*)`, `add_buffer`, `remove_buffer`, `process(data)`, `drained`, `command`, `trigger_done` (11 pointeurs) | `PW/src/pipewire/stream.h:417-457` (`PW1.0 …:338-374`) ; `PW_VERSION_STREAM_EVENTS 2` ; `trigger_done` « depuis 0.3.40 » |
| `pw_stream_state` | ERROR −1, UNCONNECTED 0, CONNECTING 1, PAUSED 2, STREAMING 3 | `stream.h:246-252` |
| `pw_buffer` | `spa_buffer *buffer`, `void *user_data`, `uint64_t size`, `uint64_t requested`, `uint64_t time` (« depuis 1.0.5 ») | `stream.h:256-278` (`PW1.0 :191`) — alloué par la bibliothèque : ne lire que `buffer` |
| `spa_buffer` | `uint32_t n_metas`, `uint32_t n_datas`, `spa_meta *metas`, `spa_data *datas` | `SPA/buffer/buffer.h:94-99` (`PW1.0 :86`) |
| `spa_data` | `uint32_t type`, `uint32_t flags`, **`int64_t fd`**, `uint32_t mapoffset`, `uint32_t maxsize`, `void *data`, `spa_chunk *chunk` | `buffer.h:68-91` (`PW1.0 :60`, `fd` `:78`) |
| `spa_chunk` | `uint32_t offset`, `uint32_t size`, `int32_t stride`, `int32_t flags` (1 = corrompu, 2 = vide) | `buffer.h:52-65` (`PW1.0 :44`) |
| `spa_meta` | `uint32_t type`, `uint32_t size`, `void *data` | `SPA/buffer/meta.h:58-62` |
| `spa_meta_header` | `flags` (2 = corrompu), `offset`, `int64_t pts`, … | `meta.h:77-87` |

Types de données (`enum spa_data_type`, `buffer.h:34-46`) : Invalid 0, **MemPtr 1, MemFd 2, DmaBuf 3**,
MemId 4, SyncObj 5. Dans un `Buffers`, `dataType` est un **masque** `1 << type`.

### 4.3 Format binaire des SPA POD

Tout POD = en-tête `{uint32_t size; uint32_t type}` (taille **du corps**), corps aligné et complété à
**8 octets** (`SPA/pod/pod.h:20`, `:42-45`). Types de base (`SPA/utils/type.h:34-53`) : None 1, Bool 2,
**Id 3, Int 4, Long 5**, Float 6, Double 7, String 8, Bytes 9, **Rectangle 10** (`{u32 w; u32 h}`),
**Fraction 11** (`{u32 num; u32 denom}`), Bitmap 12, Array 13, Struct 14, **Object 15**, Sequence 16,
Pointer 17, Fd 18, **Choice 19**.

- **Objet** : corps = `{uint32_t type; uint32_t id}` puis une suite de propriétés (`pod.h:164-173`).
  Types d'objet (`type.h:77-82`) : `Format` = 0x40003, `ParamBuffers` = 0x40004, `ParamMeta` = 0x40005.
  Identifiants de paramètres (`SPA/param/param.h:24-31`) : EnumFormat 3, Format 4, Buffers 5, Meta 6.
- **Propriété** : `{uint32_t key; uint32_t flags; spa_pod value}` puis le corps de la valeur
  (`pod.h:194-210`). Drapeaux : MANDATORY 1<<3, DONT_FIXATE 1<<4 (`:204-206`).
- **Choix** : POD de type 19 dont le corps est `{uint32_t type; uint32_t flags; spa_pod child}` suivi
  de N valeurs de `child.size` octets chacune, **sans** en-tête propre (`pod.h:140-151`). Types :
  None 0, Range 1 (défaut, min, max), Step 2, Enum 3 (défaut, alternatives…), Flags 4 (`:132-137`).
  Un format déjà fixé peut encore contenir un Choice de type None : prendre alors la première valeur.

Clés d'un objet `Format` (`SPA/param/format.h:90-130`) : `mediaType` 1 (Id ; `video` = 2,
`:18-26`), `mediaSubtype` 2 (Id ; `raw` = 1, `:29-33`), `VIDEO_format` 0x20001 (Id), `VIDEO_modifier`
0x20002 (Long, « seulement avec DMA-BUF », `:126-127`), `VIDEO_size` 0x20003 (Rectangle),
`VIDEO_framerate` 0x20004 (Fraction), `VIDEO_maxFramerate` 0x20005 (Fraction).
Formats vidéo (`SPA/param/video/raw.h:36-51`) : RGBx 7, **BGRx 8**, xRGB 9, xBGR 10, RGBA 11, **BGRA 12**
(mêmes lignes en 1.0.9, `:46`, `:50`).
Clés d'un objet `ParamBuffers` (`SPA/param/buffers.h:21-28`) : buffers 1, blocks 2, size 3, stride 4,
align 5, **dataType 6** (Choice Flags d'Int), metaType 7.

Un `EnumFormat` minimal pour l'agent est donc un objet `Format`/EnumFormat portant : mediaType = video,
mediaSubtype = raw, `VIDEO_format` = Choice Enum (BGRx ; BGRx, BGRA, RGBx, RGBA), `VIDEO_size` =
Choice Range (défaut, 1×1, 16384×16384), `VIDEO_framerate` = 0/1, `VIDEO_maxFramerate` = Choice Range
(cadence voulue, 1/1, cadence voulue) — **sans propriété `modifier`**. Le `Buffers` éventuel porte
`dataType` = Choice Flags avec le bit MemFd (et MemPtr si l'on veut l'accepter).

### 4.4 Comment Mutter et KWin choisissent MemFd ou DmaBuf

- **Mutter** propose seulement **BGRx et BGRA** (`M46/src/backends/meta-screen-cast-stream-src.c:118-125` ;
  `M51/src/backends/meta-stream-source.c:183-184`), d'abord avec modificateurs (si le GPU en a), puis
  **sans** (`M46/…:1029-1081`). Taille par défaut 1280×720 en plage 1×1 → 16384×16386, cadence par défaut
  60/1, maximum 1000/1 (`M46/…:52-58`), ou valeurs fixes d'après le moniteur (`:1011-1022`). Au format
  retenu : **propriété `modifier` présente → DmaBuf ; absente → MemFd** (`M46/…:1185-1190` ;
  `M51/…:2263-2268`). `Buffers` : 2 à 16 tampons (8 en 51), 1 bloc, alignement 16 (`M46/…:1263-1268` ;
  `M51/…:2375-2382`). Les MemFd sont créés par `memfd_create`, scellés, `maxsize = stride × hauteur`
  (`M46/…:1380-1420`). Mutter est pilote et alloue (`PW_STREAM_FLAG_DRIVER | ALLOC_BUFFERS`,
  `M46/…:1512-1516` ; `M51/…:2894-2898`) : il produit une image sur dommage, pas à cadence fixe.
- **KWin** : voir 3.4 (même règle : pas de modificateur → MemFd ; taille fixe ; BGRA/BGRx proposés pour
  ARGB8888, d'autres formats selon la sortie).
- Mutter et KWin ne proposent pas MemPtr.
- Avec MemFd et `MAP_BUFFERS`, l'image est à `data + chunk->offset`, ligne `chunk->stride` ; un
  `spa_meta_header` marqué corrompu ou un `chunk` vide signale une image à ignorer (Mutter marque
  `CORRUPTED` quand il n'a pas pu copier, `M46/…:855-862`).

## 5. Versions par distribution supportée

Relevé du 01/12/2026 : Debian par `api.ftp-master.debian.org/madison`, Ubuntu par l'API Launchpad
(paquets publiés, poches Release/Updates), Fedora par `mdapi.fedoraproject.org`, Rocky 9 par l'index
`dl.rockylinux.org/pub/rocky/9/AppStream` (AlmaLinux 9 suit la même base RHEL 9), KDE de RHEL 9 par
`mdapi` (`epel9`).

| Distribution | Mutter / gnome-shell | Plasma / KWin | krdp | PipeWire | Contrôle Mutter 1.2 | Restriction KWin 3.1 |
|---|---|---|---|---|---|---|
| Debian 12 | 43.8 / 43.9 | 5.27.5 | — | 0.3.65 (1.4.2 en backports) | aucun | `.desktop` |
| Debian 13 | 48.7 / 48.7 | 6.3.6 | 6.3.5 | 1.4.2 | aucun (access checker 48 = a11y seulement) | `.desktop` ; EIS sans contrôle |
| Ubuntu 24.04 | 46.2 (updates) / 46.0 | 5.27.11 (Kubuntu) | — | 1.0.5 | aucun | `.desktop` |
| Ubuntu 26.04 | 50.1 / 50.1 | 6.6.7 (updates) | 6.6.4 | 1.6.2 | aucun | `.desktop` ; EIS sans contrôle |
| Rocky / AlmaLinux 9 | 40.9 / 40.10 | 5.27.12 (EPEL 9) | — (absent d'EPEL 9) | 1.4.11 | aucun ; pas de `ConnectToEIS` | `.desktop` |
| Fedora 44 | 50.6 / 50.6 | 6.6.4 | 6.6.4 | 1.6.2 | aucun | `.desktop` ; EIS sans contrôle |
| Fedora 45 | 51.0 / 51.0 | 6.8.1 | 6.8.1 | 1.6.9 | aucun | **aucune hors bac à sable** |

Remarques :
- **Plasma 6 n'existe que sur Debian 13, Ubuntu 26.04, Fedora 44 et 45.** Debian 12, Ubuntu 24.04
  (Kubuntu) et RHEL 9 + EPEL livrent Plasma **5.27**, dont KWin suit le même mécanisme `.desktop`
  (`K5.27.12/src/wayland_server.cpp:122-210`, `src/utils/serviceutils.h:29-61`) mais sans EIS. Rocky 9
  a donc bien KDE, par EPEL, en Plasma 5.27.
- Pour Fedora, `mdapi` donne la même version pour la base et les mises à jour : la version réellement
  installée peut être plus récente.
- PipeWire 0.3.65 (Debian 12) n'a pas été lu ; `pw_stream_events` version 2 date de 0.3.40
  (commentaire `stream.h:452-456`), la disposition décrite en 4.2 s'y applique a priori : **à vérifier
  sur Debian 12**.

## 6. RustDesk

Faits utiles, sans reprise de code : RustDesk passe **exclusivement par le portail**
(`org.freedesktop.portal.ScreenCast` / `RemoteDesktop`, `libs/scrap/src/wayland/remote_desktop_portal.rs:109-194`),
jamais par les API de Mutter ou de KWin (aucune occurrence de `org.gnome.Mutter.RemoteDesktop` ni
`ScreenCast` dans l'arbre). Il demande `persist_mode` = 2 et réutilise le jeton de restauration
**seulement pour ScreenCast** (`libs/scrap/src/wayland/pipewire.rs:1216-1224`) ; pour RemoteDesktop, la
persistance est un « TODO » (`:1263-1264`) : le dialogue revient donc à chaque session. La capture lit
le flux par GStreamer (`pipewiresrc` avec le descripteur du portail, `always-copy`, `:298-305`). Il lit
la liste des écrans par `org.gnome.Mutter.DisplayConfig.GetCurrentState` (`display.rs:151-155`).
RustDesk ne résout donc pas le besoin « sans consentement ».

## 7. Ce que ça implique pour l'agent

1. **GNOME, toutes versions supportées (Mutter 40.9 → 51.0)** : la voie « API privée de Mutter » donne
   capture et injection **sans dialogue et sans configuration**, pour tout processus de l'utilisateur
   connecté au bus de session. Séquence : `RemoteDesktop.CreateSession` → lire `SessionId` →
   `ScreenCast.CreateSession({remote-desktop-session-id})` → `RecordMonitor(connector ou "", {cursor-mode})`
   par écran → s'abonner à `PipeWireStreamAdded` → `RemoteDesktop.Session.Start` → consommer le nœud →
   `Notify*` (présents partout ; `ConnectToEIS` seulement ≥ 46, inutile). Garder **une seule connexion
   D-Bus** pour toute la durée (les sessions sont liées au nom unique ; sa perte les ferme).
2. **Écran verrouillé sous GNOME = pas de prise en main** (sessions fermées, création refusée). L'agent
   doit détecter ce cas (propriété `LockedHint` de la session logind, ou erreur « Session creation
   inhibited ») et le dire à la console. Déverrouiller par logind est possible pour root mais relève
   d'une **décision du commanditaire** (sécurité, CDC). Même chose à l'écran de connexion GDM : pas de
   session utilisateur.
3. **Indicateur GNOME** : l'utilisateur présent voit l'icône de partage et peut tout arrêter d'un clic ;
   l'assistant doit traiter `Closed` comme une fin de session voulue.
4. **KDE Plasma 6.0 → 6.7 (Debian 13, Ubuntu 26.04, Fedora 44) et Plasma 5.27 (Debian 12, Ubuntu
   24.04, RHEL 9 + EPEL)** : installer un `/usr/share/applications/<id>.desktop` dont le premier mot de
   `Exec=` est `/usr/bin/rmm-agent` et qui déclare
   `X-KDE-Wayland-Interfaces=org_kde_kwin_fake_input,zkde_screencast_unstable_v1` ; l'assistant se
   connecte à `WAYLAND_DISPLAY`, capture par `zkde_screencast_unstable_v1.stream_output` (nœud PipeWire)
   et injecte par `org_kde_kwin_fake_input` après `authenticate` (aucun dialogue). Alternative
   d'injection en 6.1+ : `org.kde.KWin.EIS.RemoteDesktop.connectToEIS` (D-Bus, sans contrôle) mais
   exige un client EIS.
5. **Plasma 6.8+ (Fedora 45)** : rien à déclarer (client non confiné) ; garder le `.desktop`, inoffensif
   et nécessaire aux versions antérieures.
6. **PipeWire** : charger `libpipewire-0.3.so.0` par `dlopen`, déclarer nous-mêmes les quelques
   fonctions de 4.1 et les structures de 4.2, construire l'`EnumFormat` de 4.3 **sans modificateur**
   pour obtenir des MemFd lisibles par `mmap` sur Mutter comme sur KWin, avec `MAP_BUFFERS`. Formats à
   gérer : BGRx et BGRA au minimum (Mutter) ; RGBx/RGBA/xRGB… possibles sous KWin.
7. Le portail (ADR 0009, option 1) reste la seule voie **documentée et stable** ; la voie ci-dessus
   repose sur des interfaces que leurs auteurs déclarent privées. Une réouverture de l'ADR 0009 doit
   l'assumer explicitement.

## 8. Risques

- **API privée de Mutter** (« aucune compatibilité promise ») : elle a pourtant gardé ses signatures et
  ses numéros de version de 40 à 51 ; un futur contrôle d'appelant (le `MetaDbusAccessChecker` de 48
  montre que l'outil existe) fermerait la voie. À surveiller à chaque version de GNOME (veille §4.8).
- **Écran verrouillé GNOME** : bloquant pour un poste dont l'utilisateur est absent et dont la session
  s'est verrouillée (cas fréquent). Sans décision de déverrouillage, la prise en main Wayland GNOME ne
  sert qu'aux sessions ouvertes et déverrouillées.
- **KWin < 6.8, mise à jour du binaire** : après remplacement de `/usr/bin/rmm-agent` par le paquet, le
  lien `/proc/<pid>/exe` d'un assistant encore en vie pointe vers un fichier supprimé (suffixe
  « (deleted) ») et ne correspond plus au `Exec=` : les interfaces seraient refusées à une **nouvelle**
  connexion Wayland de ce processus. Relancer l'assistant après mise à jour (comportement du noyau,
  non testé ici).
- **KSycoca** : le `.desktop` doit être dans l'index KSycoca lu par KWin ; un fichier installé alors que
  la session tourne n'est peut-être pas vu immédiatement (mécanisme de rafraîchissement de KService non
  étudié). À recetter : installation de l'agent pendant une session Plasma ouverte.
- **`fake_input` « TODO: make secure »** et retrait du contrôle `.desktop` en 6.8 : KDE annonce aller
  vers le protocole *security context* ; une restriction future des clients non confinés reste possible.
- **Indicateur et écran verrouillé sous KDE** : non étudiés (capture `zkde_screencast` pendant le
  verrouillage, présence d'un indicateur de partage hors portail). À recetter.
- **PipeWire 0.3.65 (Debian 12)** non lu ; `target_id` par identifiant de nœud déprécié (préférer
  `target.object` avec le numéro de série, à obtenir du registre, ou garder l'identifiant tant qu'il
  fonctionne) ; formats HDR/10 bits de KWin non traités par un `EnumFormat` limité à 8 bits.
- **Coût** : sans DmaBuf, le compositeur recopie l'image GPU vers la mémoire à chaque trame ; acceptable
  pour un bureau distant, à mesurer (lot 4).
