# ADR 0010 — Bureau distant Linux (X11) : assistant sous le compte de l'utilisateur, x11rb, tuiles JPEG

- **Statut** : accepté (vérifié en CI sans serveur X ; recette réelle sur une machine Linux X11 à
  jouer, voir « Ce qui reste à prouver »)
- **Date** : 2026-11-27
- **Lot** : 9 (« le bureau distant fonctionne sous X11 ») ; reprend les exigences du lot 4 (CDC §6.2,
  critères 2, 4, 5, 6, 7, 8 ; §4.3 mécanisme 5 ; §4.5 ; §7.1 S8, S9) ; Wayland : ADR 0009.

## Question

Comment capturer l'écran et injecter clavier et souris d'une session X11 depuis l'agent Linux
(service systemd en root), avec les mêmes garanties que sous Windows (ADR 0006) : un seul encodage
par session, consentement configurable, aucun code repris de RustDesk ou MeshCentral (§4.2), Rust
pur dans la mesure du possible ?

## Contraintes qui décident

1. Le serveur X d'une session appartient à l'utilisateur ; s'y connecter demande son cookie
   (`XAUTHORITY`) et son affichage (`DISPLAY`), qui ne sont pas dans l'environnement du service.
2. L'agent sait déjà lancer un processus **sous le compte de l'utilisateur de la console, avec
   l'environnement de sa session** (contexte `LoggedOnUser`, `rmm_agent_linux::session` et `RunAs`,
   livrés par ce lot).
3. Pas de bibliothèque C nouvelle dans l'agent (les binaires sont liés à glibc 2.34 par zig, sans
   bibliothèque graphique du système) ; pas d'encodeur H.264 en Rust pur mûr.
4. La chaîne de capture (géométrie, débit, tuiles JPEG, `Pipeline`) existe déjà pour Windows et est
   portable : elle a été extraite dans `crates/desktop` (`rmm-desktop`) pour être partagée.

## Options étudiées

| Option | Verdict |
|---|---|
| Capture **dans le service root**, connecté au serveur X avec le cookie lu dans la ligne de commande de Xorg (`-auth …`) | Écarté : le service lirait des fichiers d'autorisation d'un autre compte et ouvrirait une connexion X root ; un processus de plus à durcir dans le service lui-même ; aucune isolation entre l'analyse des messages du serveur X et le compte root. |
| **Assistant lancé sous le compte de l'utilisateur** (retenu) | Même schéma que l'assistant `SYSTEM` de Windows, mais **avec moins de droits** : le binaire de l'agent relancé en `rmm-agent desktop-helper` sous l'uid, les groupes et l'environnement de la session (`DISPLAY`, `XAUTHORITY`). Il ne peut rien que l'utilisateur ne puisse déjà. |
| Xlib/XCB, XShm via `libX11`/`libxcb` (bibliothèques C) | Écarté (contrainte 3) : dépendance d'exécution aux bibliothèques X du poste, édition des liens croisée compliquée. |
| `xcap` | Écarté : même réserve qu'au §4.5 (capture vidéo « WIP »), et il tire des bibliothèques C (XCB) sous Linux. |
| **`x11rb`** (retenu) | Protocole X en Rust pur sur la socket (pas de Xlib) : `GetImage` (capture), RandR 1.5 `GetMonitors` (écrans), XTEST `FakeInput` (injection). Licence MIT/Apache-2.0. |
| H.264 (openh264, x264, VA-API) | Écarté pour cette version (bibliothèques C) ; **tuiles JPEG** (encodeur Rust pur déjà utilisé en repli sous Windows), annoncées au technicien par le contrôle `encoder`. |

**RustDesk et MeshCentral n'ont pas été lus pour ce lot** : rien n'en est repris, pas de note dans
`docs/reference/`.

## Décision

### Ouverture d'une session

1. Le service lit la session active du siège `seat0` (état de `systemd-logind`, même source que le
   contexte `LoggedOnUser`) :
   - personne, écran de connexion (`CLASS=greeter`), console texte → `no_interactive_session` ;
   - **`TYPE=wayland` → `wayland_session`** (ADR 0009 : non pris en charge, message explicite dans la
     console) ; depuis l'ADR 0025, GNOME et KDE Plasma sous Wayland sont pris en charge, seuls les
     autres compositeurs sont refusés ;
   - `TYPE=x11` → suite. La présence de `DISPLAY` ne suffit jamais (Xwayland).
2. **Consentement** (modes du groupe, S9 ; mêmes états que sous Windows) : dialogue affiché **sous le
   compte de l'utilisateur** par un outil standard du bureau — `ask` : `zenity --question` (20 s),
   sinon `kdialog --yesno` ; refus → `consent_denied`, délai → `consent_timeout`, **aucun outil de
   dialogue → refus** (un dialogue qui ne peut pas s'afficher vaut refus) ; `notify` :
   `notify-send`, sinon `zenity --notification`, sinon `kdialog --passivepopup` (une notification
   impossible est journalisée, la session s'ouvre) ; `none` : rien. Le texte ne mentionne pas le
   presse-papiers, qui n'est pas relayé sous Linux.
3. **Assistant** : `/usr/bin/rmm-agent desktop-helper`, lancé avec `RunAs` (uid, gid, groupes,
   environnement de la session, répertoire personnel), dans son propre groupe de processus, tué avec
   la session. Ses tubes standard sont deux tubes anonymes créés par le service : personne d'autre
   ne les tient. Trames préfixées par leur longueur (`rmm_desktop::framing`, le cadrage des tubes
   nommés de Windows).
4. **Observation de la console** (toutes les secondes) : si la session active change (déconnexion,
   changement d'utilisateur), le bureau se ferme (`no_interactive_session`, trame `Close` au
   technicien). Il n'y a pas, sous Linux, de cas « session commencée sans personne puis utilisateur
   qui arrive » : sans utilisateur, la session est refusée.

### Assistant

- Écrans : moniteurs RandR (nom, position, principal) ; sans RandR, la fenêtre racine.
- Capture : `GetImage` `ZPixmap` de la zone choisie sur la fenêtre racine ; formats acceptés :
  pixels de 32 bits, ordre `LSBFirst` (B, G, R, X), profondeur 24 ou 32 ; un autre format est refusé
  explicitement. Image inchangée → rien n'est encodé.
- Encodage : `rmm_desktop::pipeline::Pipeline` avec `JpegTiles` (tuiles 64×64 modifiées) ; mêmes
  contrôles que sous Windows (image clé à l'arrivée d'un spectateur, choix d'écran, qualité,
  mesures, `ping`/`pong`). **Un seul encodage par session**, diffusé par le relais.
- Injection : XTEST, touches par **position physique** (`KeyboardEvent.code` → code `evdev` + 8),
  pointeur en coordonnées absolues de la fenêtre racine, boutons 1 à 3, 8 et 9, molette en clics des
  boutons 4 à 7 ; tout est relâché à la perte du focus et en fin de session. Contrôles revérifiés
  (rôle spectateur) par le service **et** par l'assistant.
- Sans objet sous X11 : Ctrl+Alt+Suppr (ignoré), presse-papiers (non relayé).

### Droits, et pourquoi le cloisonnement tient

- L'assistant a **exactement** les droits de l'utilisateur de la session : il ne voit et ne pilote
  que ce que l'utilisateur voit et pilote. Rien n'est exécuté en root dans la session graphique.
- L'utilisateur peut observer ou tuer son propre assistant (même compte) : il peut donc lire les
  entrées que le technicien envoie à **sa** session et couper la prise en main — ce qui est attendu
  d'un poste dont il est l'utilisateur.
- Le service ne lit aucun fichier d'autorisation X ; l'environnement de la session est filtré par une
  liste blanche (pas de `LD_PRELOAD`).

### Motif rendu à la console

Le relais ferme la session refusée par une trame de fin au format stable
`refusée par l'agent : <motif>` (`consent_denied`, `wayland_session`, `no_interactive_session`…).
Un affichage indisponible y ajoute sa cause : `refusée par l'agent : display_unavailable (<cause>)`,
`<cause>` parmi `display_invalid`, `display_unreachable`, `authorization_refused`,
`unsupported_format`, `helper_exited`, `other`. Le détail libre de l'agent n'est pas transmis au
navigateur (il peut nommer des chemins de la session) : il reste dans l'audit `channel.refused`.

## Vérification

- **En CI (`seve test`), sans serveur X** (les runners n'ont ni Xvfb ni Xorg, vérifié le 2026-11-27) :
  touches (toutes celles de l'agent Windows, sans doublon), traduction des entrées (positions par
  écran, réduction, molette, relâchement), consentement (textes, ordre des outils, issues, recherche
  dans `PATH`), écrans RandR, formats d'image, aiguillage des contrôles, charge CPU, connexion X
  impossible → erreur explicite, refus `wayland_session` et `no_interactive_session` par la
  plateforme avec un état de logind factice ; chaîne de capture et tuiles JPEG (`rmm-desktop`).
- **Non vérifié en CI** : capture `GetImage` et injection XTEST réelles, dialogues zenity/kdialog,
  lancement de l'assistant sous un autre compte (runner non root).

## Ce qui reste à prouver (recette sur une vraie machine Linux)

Debian 12 ou Ubuntu 24.04, session « GNOME sur Xorg » : prise en main, clavier (disposition
française), souris, molette, deux écrans, deux techniciens ; modes `ask` (accepter, refuser, laisser
expirer), `notify`, `none` ; déconnexion de l'utilisateur pendant la session ; session Wayland →
message « session X11 requise » ; latence perçue (mesurée et consignée, comme pour le lot 4).

## Limites assumées et suites possibles

- Débit et CPU : sans MIT-SHM ni H.264, chaque image traverse la socket X puis est découpée en tuiles
  JPEG ; adapté à l'assistance (bureautique), moins à la vidéo. Suites : MIT-SHM (`x11rb` le permet),
  encodeur matériel.
- Pas de prise en main de l'écran de connexion (greeter) ni du verrouillage d'un autre compte.
- Presse-papiers non relayé (sélection X `CLIPBOARD` à implémenter).
