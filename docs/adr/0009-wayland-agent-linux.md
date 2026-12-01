# ADR 0009 — Bureau distant Linux : Wayland non supporté en v1, session X11 requise

- **Statut** : **remplacé** par l'[ADR 0025](0025-bureau-distant-wayland.md) (2026-12-01 : GNOME et
  KDE Plasma pris en charge sous Wayland, sans dialogue, par les interfaces de Mutter et de KWin ;
  les autres compositeurs restent refusés). Décision d'origine : accepté (décision documentaire ;
  aucun test réel de compositeur possible en CI, voir « Test réel »)
- **Date** : 2026-11-27
- **Exigences** : CDC lot 9 (« le support Wayland fait l'objet d'une décision explicite, dite
  publiquement »), §4.5 réserve 2, §9.3 point 3, §9.4 ; risque R3 (§13 : « décider publiquement », annoncer « bureau distant Linux (X11) »).

## Question

Sous Linux, le bureau distant (lot 4 porté au lot 9) doit fonctionner sous X11. Que fait-on des
sessions **Wayland**, désormais par défaut sur GNOME (Debian 12 et 13, Ubuntu 24.04 et 26.04,
Rocky/AlmaLinux 9) et KDE Plasma 6 ? Supporté, partiellement supporté, ou non supporté — et comment
l'agent se comporte-t-il face à une telle session ?

## Ce qui rend Wayland différent de X11

Sous X11, n'importe quel client autorisé par le serveur X (cookie `XAUTHORITY`) peut lire tout
l'écran (`GetImage`, MIT-SHM) et injecter clavier et souris (extension XTEST). Sous Wayland, c'est
**délibérément impossible** : le compositeur ne donne à un client que ses propres surfaces. La capture
et l'injection passent par des interfaces propres à chaque compositeur, ou par le **portail**
`xdg-desktop-portal` :

- `org.freedesktop.portal.ScreenCast` (version 6 documentée) : flux PipeWire de l'écran ;
- `org.freedesktop.portal.RemoteDesktop` (version 2 documentée) : injection, par appels D-Bus
  `Notify*` ou par une connexion EIS (libei, `ConnectToEIS`, version 2) ;
- `org.freedesktop.portal.Clipboard` (version 1) : presse-papiers, à demander avant le début de la
  session.

Sources : documentation de xdg-desktop-portal, pages `doc-org.freedesktop.portal.ScreenCast`,
`…RemoteDesktop` et `…Clipboard` (flatpak.github.io/xdg-desktop-portal, relues le 2026-11-27).

## Options

1. **Supporté (portail).** Un assistant lancé dans la session de l'utilisateur ouvre une session
   RemoteDesktop + ScreenCast, lit le flux PipeWire, injecte par EIS.
2. **Partiellement supporté** : capture seule (ScreenCast), sans injection ; ou capture de Xwayland.
3. **Interfaces propres aux compositeurs** (`wlr-screencopy` + `virtual-keyboard` pour wlroots,
   API Mutter `org.gnome.Mutter.RemoteDesktop`, KWin…).
4. **Non supporté en v1 (retenu)** : session Wayland **détectée et refusée** avec un message
   explicite ; la session X11 reste prise en charge.

## Analyse

**Option 1 — le portail.**

- *Consentement.* `Start()` « présente généralement un dialogue » à l'utilisateur. Depuis la version
  2 de RemoteDesktop, `SelectDevices()` accepte `persist_mode` (2 : « jusqu'à révocation explicite »)
  et `Start()` rend un `restore_token` ; un jeton est **à usage unique** (le suivant est rendu par le
  `Start()` qui l'a consommé) et, s'il ne peut pas être restauré, « l'utilisateur est sollicité
  normalement ». Le consentement n'est donc **pas** obligatoirement redemandé à chaque session, mais
  il l'est **la première fois**, et chaque fois que le jeton est perdu : l'assistant doit garder une
  chaîne de jetons à usage unique, par utilisateur, et une prise en main sur un poste **sans personne
  devant** échoue tant qu'aucun utilisateur n'a cliqué une première fois. C'est l'inverse du besoin
  d'un RMM (dépanner un poste dont l'utilisateur est absent, mode de consentement `none` du groupe).
- *Atteignabilité.* Le portail est un service du **bus D-Bus de session** de l'utilisateur. L'agent
  est un service système root : il lui faut un assistant lancé dans la session (même mécanisme que le
  contexte `LoggedOnUser` livré par ce lot), avec l'environnement de la session, et l'identité
  d'application que le portail attribue à un processus hors bac à sable dépend du compositeur.
- *Écran de connexion.* À l'écran de connexion (GDM sous Wayland), il n'y a pas de session
  utilisateur, donc **pas de portail** : aucune prise en main possible avant ouverture de session.
- *Implémentations divergentes.* Le portail délègue à un « backend » par bureau
  (`xdg-desktop-portal-gnome`, `-kde`, `-wlr`) ; la version d'interface, la persistance, EIS et le
  presse-papiers diffèrent selon le bureau et sa version sur les distributions supportées
  (plusieurs versions de GNOME et de Plasma). Chaque combinaison serait à recetter.
- *Briques Rust.* Il faudrait un client D-Bus (`zbus`), un client PipeWire (liaisons C `pipewire-rs`,
  ou une implémentation du protocole), libei (C) ou son équivalent : la réserve 2 du CDC §4.5 constate
  que les crates Wayland/portail recensés comptent quelques milliers de téléchargements.

**Option 2 — capture seule, ou Xwayland.** Une capture sans clavier ni souris n'est pas un bureau
distant (critère 3 du lot 4). Xwayland (variable `DISPLAY` présente aussi sous Wayland) ne contient
que les fenêtres des applications X : la capture X11 y verrait un écran noir ou partiel, et XTEST
n'atteindrait que ces applications. **C'est un piège à éviter explicitement** : la présence de
`DISPLAY` ne prouve pas une session X11 ; seul le type de session de logind (`TYPE=x11` /
`TYPE=wayland`) fait foi.

**Option 3 — interfaces propres aux compositeurs.** Trois implémentations au moins (Mutter, KWin,
wlroots), dont certaines réservées aux clients privilégiés du compositeur ; coût et fragilité
multipliés, hors de proportion avec un parc « très majoritairement Windows » (§9.4).

## Décision

**Wayland n'est pas supporté en v1 pour le bureau distant.** Phrase publique (reprise dans
`docs/exploitation/agent-linux.md` §4) :

> **Le bureau distant de l'agent Linux exige une session X11.** Les sessions Wayland ne sont pas
> prises en charge dans cette version : la prise en main est refusée avec un message explicite. Pour
> dépanner un poste en Wayland, l'utilisateur choisit « GNOME sur Xorg » (ou l'équivalent X11 de son
> bureau) à l'écran de connexion, ou l'administrateur désactive Wayland dans le gestionnaire de
> connexion (`WaylandEnable=false` dans `/etc/gdm3/custom.conf` ou `/etc/gdm/custom.conf`).
> Les commandes, le terminal, l'inventaire, les paquets et les transferts de fichiers fonctionnent
> quel que soit le type de session.

Comportement de l'agent :

1. Le type de session est lu dans l'état de `systemd-logind` (`TYPE=` de la session active du siège
   `seat0`, `rmm_agent_linux::session`), **jamais** déduit de `DISPLAY`.
2. Session `wayland` → la jambe agent est refusée avec un motif dédié, que la console traduit
   (FR/EN) par « session Wayland non prise en charge : session X11 requise ».
3. Session `x11` → bureau distant (lot 9, phase X11). Personne à la console, ou écran de connexion →
   `no_interactive_session`.

Ce qui n'est **pas** touché par cette décision : le contexte `LoggedOnUser` des commandes et du
terminal fonctionne en Wayland comme en X11 (l'environnement de la session — `WAYLAND_DISPLAY`,
`XDG_RUNTIME_DIR`, bus de session — est transmis).

## Conséquences

- Les postes Linux de bureau récents demandent une action (session X11) pour être pris en main ; les
  serveurs (cible principale de Linux, §9.4) ne sont pas concernés.
- La décision est à **rouvrir** quand l'une de ces conditions sera remplie : persistance du
  consentement RemoteDesktop disponible sur toutes les distributions supportées, briques Rust mûres
  (D-Bus, PipeWire, EIS), et une demande client qui le justifie. La voie serait alors l'option 1 avec
  un assistant dans la session, dans un chantier chiffré à part (CDC lot 9 : « hors bureau distant
  Wayland, non chiffrable à ce stade »).
- Retirer X11 d'une distribution supportée (GNOME prévoit de supprimer sa session X11) rendrait le
  bureau distant indisponible sur cette distribution : à surveiller dans la veille (§4.8) et à
  signaler au commanditaire avant d'ajouter une version de distribution à la liste publique.

## Test réel

- **Pas de test de compositeur** : les runners n'ont ni serveur graphique, ni compositeur Wayland, ni
  bus de session. La décision repose sur la documentation citée et sur les contraintes ci-dessus,
  pas sur un essai.
- **Détection testée en CI** : la lecture de `TYPE=wayland` / `TYPE=x11` / `TYPE=tty` dans l'état de
  logind (fichiers factices, `crates/agent-linux/src/session.rs`), et le refus `wayland_session` de
  la plateforme Linux sur une session `TYPE=wayland` (`crates/agent/src/linux.rs`, test
  `le_bureau_d_une_session_wayland_est_refuse_explicitement`) ; traduction du motif par la console
  (`apps/console/tests/unit/terminal-session.spec.ts`). Bureau X11 : ADR 0010.
- **À recetter sur une vraie machine** : Ubuntu 24.04 en session GNOME Wayland (refus et message) et
  en session « GNOME sur Xorg » (prise en main).
