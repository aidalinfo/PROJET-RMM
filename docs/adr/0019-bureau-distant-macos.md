# ADR 0019 — Bureau distant macOS : assistant dans la session de l'utilisateur, frameworks chargés à l'exécution

- **Statut** : accepté (vérifié en CI, y compris l'analyse clippy et la compilation pour les deux
  cibles Apple ; **recette réelle sur un Mac à jouer**, voir « Ce qui reste à prouver »)
- **Date** : 2026-11-30
- **Lot** : 10, phase 2 (« bureau distant sur l'agent macOS ») ; reprend les exigences du lot 4
  (CDC §6.2 critères 2, 4, 5, 6, 7, 8 ; §4.3 mécanisme 5 ; §7.1 S8, S9) ; Windows : ADR 0006 ;
  X11 : ADR 0010 ; signature de l'agent macOS : ADR 0017.
- **Révisé par** : ADR 0033 (issue #52, 16/12/2026) : l'assistant est relié au démon par une paire
  de sockets Unix (plus par des tubes) et vérifie que le pair est root avant tout appel TCC ; le
  binaire est signé avec le *hardened runtime*. Issue #285 (24/12/2026) : l'utilisateur de la console
  n'est plus lu dans le texte de `scutil`, mais par `SCDynamicStoreCopyConsoleUser`
  (SystemConfiguration, chargé à l'exécution comme les autres frameworks). L'UID fait foi, le nom
  vient de la base des comptes ; si elle se contredit ou ne répond pas, aucun utilisateur. Une prise en
  main ouverte ne surveille que l'UID.

## Question

Comment voir l'écran d'un Mac et piloter son clavier et sa souris depuis l'agent macOS — démon root
du domaine `system` de launchd —, au même niveau que Windows et Linux X11 (consentement selon le
groupe, second technicien, plusieurs écrans, presse-papiers), **sans changer la chaîne de
construction** : compilation croisée depuis Linux par cargo-zigbuild, **sans SDK Apple** (licence :
le SDK ne peut pas aller sur les runners), et `finalize.sh` qui refuse tout binaire liant un
framework ?

## Contraintes qui décident

1. **Le démon ne voit pas la session graphique.** Un processus du domaine `system` n'a pas accès au
   serveur de fenêtres de la session Aqua de l'utilisateur : la capture et l'injection doivent se
   faire depuis un processus placé dans **l'espace d'amorçage de la session de l'utilisateur**.
2. **Aucun framework lié.** ScreenCaptureKit, CoreGraphics, CoreMedia, CoreVideo,
   ApplicationServices et AppKit ne peuvent être ni liés (pas de SDK, refus de `finalize.sh`) ni
   déclarés par une caisse qui pose un `#[link]` vers eux. Ils sont tous dans le cache partagé de
   dyld : `dlopen("/System/Library/Frameworks/X.framework/X")` les charge à l'exécution, `dlsym`
   rend leurs fonctions C, le runtime Objective-C (`/usr/lib/libobjc.A.dylib`) leurs classes et
   méthodes.
3. **TCC.** La capture exige l'autorisation « Enregistrement de l'écran et de l'audio du système »,
   l'injection l'autorisation « Accessibilité ». Elles sont accordées à un **binaire** (identité de
   signature, ADR 0017), par un clic dans les Réglages (un profil MDM ne peut pas accorder
   l'enregistrement de l'écran).
4. La chaîne de capture commune (`rmm-desktop` : écrans, débit, tuiles JPEG, `Pipeline`) et le
   schéma « assistant relié au service par ses tubes standard » (ADR 0010) existent et sont testés.

## Options étudiées

### Où tourne la capture

| Option | Verdict |
|---|---|
| Capture **dans le démon** | Impossible (contrainte 1). |
| **LaunchAgent** par utilisateur (`/Library/LaunchAgents`, `launchctl bootstrap gui/<uid>`), relié au démon par une socket Unix (pair authentifié par `getpeereid`) | Écarté pour cette phase : un plist de plus à installer et désinstaller, une socket hors du répertoire 0700 de l'agent, un processus résident dans chaque session. Garde un intérêt (voir « TCC : quel processus est responsable ») : **solution de repli** si la recette montre que l'autorisation n'est pas attribuée au binaire de l'agent. Le transport de la boucle commune est déjà abstrait (`Read` + `Write`). |
| **Assistant lancé à la demande** dans la session (retenu) | Même schéma que Linux : `launchctl asuser <uid> sudo -n -H -u <nom> -- rmm-agent desktop-helper` (la ligne des commandes `LoggedOnUser`, déjà recettée sur un Mac : `launchctl asuser` place le processus dans l'espace d'amorçage de la session, `sudo` change d'identité). Ses entrée et sortie standard sont **deux tubes anonymes** créés par le démon : pas de port réseau, pas de socket nommée, personne d'autre ne les tient (`sudo` ne transmet que les descripteurs 0 à 2, c'est tout ce qu'il faut). L'assistant a exactement les droits de l'utilisateur et meurt avec la session. |

**Fenêtre de connexion** (personne n'est connecté : le système donne `loginwindow`) : **pas de capture
dans cette phase**, refus explicite `no_interactive_session`, comme sous Linux. Capturer la fenêtre de
connexion exige un processus dans le contexte `LoginWindow` de launchd (`LimitLoadToSessionType`) et
d'autres autorisations ; c'est une suite possible.

### Capture

| Option | Verdict |
|---|---|
| `CGDisplayCreateImage` | Écarté : rendue obsolète par macOS 15 (remplacée par ScreenCaptureKit). |
| `SCStream` (flux continu) | Écarté pour cette phase : il faut **déclarer une classe Objective-C à l'exécution** (`objc_allocateClassPair`, protocole `SCStreamOutput`) et gérer la file de ScreenCaptureKit ; plus fluide, à reprendre si la recette mesure une cadence insuffisante. |
| **`SCScreenshotManager`** `captureSampleBufferWithFilter:configuration:completionHandler:` (retenu, macOS 14+) | Une image par appel, format imposé (`kCVPixelFormatType_32BGRA`), curseur compris (`showsCursor`), une méthode de classe et un bloc de fin : rien à déclarer. macOS 26 et 27 (versions supportées) l'ont ; sur un système qui ne l'a pas, l'assistant le dit (méthode absente → refus `display_unavailable (other)` avec le nom de la méthode). |

- **Écrans** : `CGGetActiveDisplayList`, `CGDisplayBounds` (une **fonction C** : aucune méthode
  Objective-C qui rend une structure n'est appelée, ce qui évite `objc_msgSend_stret` sur x86_64),
  `CGMainDisplayID` ; un filtre `SCContentFilter` par écran (`SCShareableContent`, apparié par
  `displayID`). Plusieurs écrans : choix d'un écran ou de tous, assemblés.
- **Retina** : tout est en **points** de l'espace global de CoreGraphics, seul espace cohérent entre
  un écran Retina (2 pixels par point) et un écran externe (1 pixel par point), et celui des
  événements injectés. L'image est capturée à la taille en points (ScreenCaptureKit la réduit) : un
  pixel de l'image vaut un point du poste. Moitié moins de données qu'en pleine définition, net pour
  l'assistance ; l'échelle de chaque écran est relevée et journalisée. Pleine définition : suite
  possible.

### Encodage

**Tuiles JPEG** (`rmm-desktop`, Rust pur, comme X11), annoncées au technicien par le contrôle
`encoder`. VideoToolbox (H.264 matériel) n'est pas retenu : en chargement dynamique, il faut créer
une `VTCompressionSession` avec des dictionnaires CoreFoundation, un rappel C, puis convertir chaque
`CMSampleBuffer` (format `avcC`, longueurs de NAL) en flux Annex B avec SPS et PPS extraits du
`CMFormatDescription` — beaucoup de code non testable sans Mac, pour un gain qui n'est pas
nécessaire à l'assistance. Suite possible après mesure.

### Entrées

`CGEventCreateKeyboardEvent`, `CGEventCreateMouseEvent`, `CGEventCreateScrollWheelEvent2`, postés au
niveau HID (`CGEventPost(kCGHIDEventTap)`), depuis une source `kCGEventSourceStateHIDSystemState`
sans mise en sourdine des événements locaux :

- **touches par position** : `KeyboardEvent.code` → code virtuel `kVK_*` (table de
  `HIToolbox/Events.h`, mêmes choix que Chromium) ; la **disposition du clavier du poste**
  s'applique. Sans équivalent sur un Mac (ignorées, liste testée) : Pause, Arrêt défil, Impr. écran,
  F21 à F24, touches multimédia et de navigateur ;
- **modificateurs suivis** et posés sur chaque événement clavier et souris (`CGEventSetFlags`) ; une
  touche de modification est un `kCGEventFlagsChanged` ;
- **glisser** : un déplacement bouton enfoncé est un `…MouseDragged` ; **double clic** : nombre de
  clics porté par l'événement (`kCGMouseEventClickState`, 500 ms, 4 points) ;
- molette en lignes (un cran = une ligne, au plus dix), positif vers le haut ;
- tout est relâché à la perte du focus et en fin de session ; contrôles revérifiés (rôle spectateur)
  par le démon **et** par l'assistant.

### Consentement

Modes du groupe (`ask`, `notify`, `none`), mêmes issues que Windows et Linux. Dialogue
`osascript` (`display dialog`, programme du système, aucun framework lié) lancé dans la session et
sous le compte de l'utilisateur par la même ligne que l'assistant. Les textes (nom du technicien
compris) passent en **arguments du script** (`on run argv`), jamais dans le source AppleScript :
pas d'injection possible. `ask` : « Refuser » / « Accepter », 20 s (`giving up after`) → acceptation,
`consent_denied` (bouton d'annulation, code 1), `consent_timeout` (`gave up:true`) ; dialogue
impossible → refus. `notify` : même dialogue à un bouton, fermé seul au bout de 10 s, non attendu ;
impossible → journalisé, la session s'ouvre. Le texte annonce le presse-papiers partagé.

### Presse-papiers

Comme sous Windows : **automatique dans les deux sens, annoncé** dans le consentement.
`NSPasteboard generalPasteboard` (AppKit chargé à l'exécution), type `public.utf8-plain-text`,
relevé du `changeCount` toutes les 500 ms, pas d'écho du texte que le technicien vient de déposer,
taille bornée par le protocole. AppKit absent → session sans presse-papiers (journalisé).
L'assistant journalise, une fois par session et sans rien du contenu, chaque étape franchie et chaque
cause d'échec (`crates/desktop/src/clipboard.rs` ; lecture du journal : test 11 du § 10.2 de
`agent-macos.md`).

### Autorisations TCC

Avant toute capture, l'assistant lit `CGPreflightScreenCaptureAccess` puis `AXIsProcessTrusted`. Si
l'une manque, il **demande** l'autorisation (`CGRequestScreenCaptureAccess`,
`AXIsProcessTrustedWithOptions` avec `kAXTrustedCheckOptionPrompt`) puis **refuse la session avec
une cause typée** : `display_unavailable (screen_recording_denied)` ou `(accessibility_denied)`.
La console affiche quoi faire sur le poste (Réglages Système → Confidentialité et sécurité → …),
le détail (chemin du binaire) va au journal d'audit `channel.refused`. Les deux autorisations sont
exigées : un écran visible sans clavier ni souris serait une prise en main qui échoue sans
explication. Les deux causes sont des **ajouts compatibles** au protocole (`DisplayFailure`, avec
`#[serde(other)] Other` : une console ou un serveur plus anciens y voient `other`).

**TCC : quel processus est responsable.** TCC attribue une demande au « processus responsable »,
hérité de parent en enfant depuis le processus lancé par launchd. Lancé par le démon à travers
`launchctl asuser` et `sudo`, l'assistant a vraisemblablement **le démon** pour responsable — c'est
**le même binaire** (`/Library/Application Support/rmm-agent/bin/rmm-agent`), donc la même identité
de signature : l'autorisation accordée à ce chemin vaut pour les deux. Ce point n'est pas documenté
par Apple pour `launchctl asuser` et **doit être vérifié en recette** (`launchctl procinfo <pid>`,
étape 1 du § 10 de `agent-macos.md`) ; l'invite automatique peut ne pas s'afficher pour un
responsable du domaine `system`, d'où la procédure manuelle documentée. Si l'autorisation n'est pas
prise en compte, la solution de repli est le LaunchAgent (tableau ci-dessus), dont l'assistant est
son propre responsable.

**Droits du binaire (note après la recette M2, 30/11/2026).** L'assistant tourne sous le compte de
l'utilisateur : ce compte doit traverser le répertoire de l'agent et exécuter le binaire. Installé
en 0700 jusqu'à la 0.2.0, le répertoire bloquait `sudo -u` (« unable to execute … Permission
denied », vu `helper_exited`) et empêchait aussi le sélecteur « + » des Réglages d'atteindre le
binaire. Décision : répertoire de l'agent **0711** (traversée seule, pas de listage), `bin/` et
binaire **0755** root ; `agent.toml` 0600, `state/` et `packages/` 0700 inchangés. Le démon ajoute
les bits manquants à chaque démarrage (postes déjà installés, mises à jour), sans jamais en retirer,
et vérifie avant le consentement que le binaire est exécutable par l'utilisateur : sinon, refus
typé `display_unavailable (helper_launch_failed)` (ajout compatible, comme les causes TCC). Le
binaire reste à son emplacement (autorisations TCC et auto-mise à jour attachées à ce chemin ;
alternatives écartées : `docs/exploitation/agent-macos.md` § 6).

### Chargement à l'exécution : comment, et ce qui protège d'un plantage

- `crates/agent-macos/src/desktop/ffi/` contient **tout** le code `unsafe` du bureau distant macOS,
  chaque bloc commenté (`// SAFETY:`, imposé par `#![deny(clippy::undocumented_unsafe_blocks)]`) :
  chargeur (`dlopen`/`dlsym`), runtime Objective-C (`objc_getClass`, `sel_registerName`,
  `objc_msgSend` appelé sous la signature exacte de chaque méthode, réserves `autoreleasepool`),
  **blocs construits à la main** (littéral « Block ABI » de Clang, `isa = _NSConcreteStackBlock` de
  `libSystem`, fonctions de copie et de destruction qui tiennent un `Arc` sur le contexte : la copie
  faite par ScreenCaptureKit garde la fermeture vivante même si la réponse arrive après le délai
  d'attente).
- Aucune caisse nouvelle (ni `objc2` ni `block2`) : rien ne pose de `#[link]`, `Cargo.lock` ne
  change que d'une arête interne, et `finalize.sh` garde son refus de tout framework.
- **Tous les symboles d'un groupe sont résolus avant le premier appel** ; framework, fonction,
  classe ou méthode absents (macOS trop ancien) → `LoadError` nommée, rendue au technicien comme
  `display_unavailable (other)` et à l'audit avec son nom — jamais un plantage. Testé avec un
  **chargeur simulé** (symbole absent, framework absent) et avec le chargeur réel sous Linux (aucun
  framework : compte rendu d'échec puis arrêt).

### Partage avec Linux

La boucle de l'assistant (fils de lecture, d'injection, d'écriture et du presse-papiers ; `pong`
hors capture, défaut L1 du lot 9) est extraite dans `rmm_desktop::helper::serve`, derrière deux
traits (`Injector`, `Clipboard`) ; côté service, le lancement, le compte rendu de démarrage, le
relais et l'observation de la console sont dans `crates/agent/src/desktop_helper.rs`. Linux X11 et
macOS les partagent ; les tests existants de Linux les couvrent toujours.

## Décision

1. Démon : utilisateur de la console (SystemConfiguration, issue #285) ; personne ou fenêtre de connexion →
   `no_interactive_session` ; consentement `osascript` ; assistant `rmm-agent desktop-helper` lancé
   par `launchctl asuser <uid> sudo -n -H -u <nom>`, tubes anonymes, compte rendu de démarrage
   attendu 20 s ; observation de la console chaque seconde (changement d'utilisateur → fermeture,
   `no_interactive_session`).
2. Assistant : autorisations TCC d'abord (refus typé si l'une manque), ScreenCaptureKit
   (`SCScreenshotManager`), tuiles JPEG, CoreGraphics pour les entrées, `NSPasteboard` ; tout chargé
   à l'exécution.
3. L'agent macOS annonce la capacité `desktop` ; la console propose « Prendre la main » sur un Mac
   (`DESKTOP_OS_FAMILIES`), sans Ctrl+Alt+Suppr (sans objet sur un Mac), avec le presse-papiers.
4. Second technicien : inchangé (le relais diffuse un seul flux et demande une image clé à chaque
   arrivée ; le consentement vaut pour la session, ADR 0006).

## Vérification

- **En CI (`seve test`)**, sous Linux : touches (toutes celles de l'agent Windows, absentes listées,
  pas de doublon, valeurs de `Events.h`), traduction des entrées (modificateurs, double clic,
  glisser, molette, relâchement), écrans en points et assemblage, consentement (textes, script fixe
  et textes en arguments, issues), autorisations (ordre, causes, détail), blocs (copie, appel,
  destruction, disposition binaire), chargement (chargeur simulé : symbole et framework absents ;
  chargeur réel : `dlsym` de la libc, frameworks introuvables), assistant sans frameworks (compte
  rendu d'échec puis arrêt), charge CPU (`getrusage`), boucle commune (pong et entrées pendant une
  capture, presse-papiers sans écho), lancement de l'assistant et compte rendu côté service, refus
  `screen_recording_denied` typé, ligne de commande `desktop-helper` ; console : onglet et
  « Prendre la main » sur macOS, Ctrl+Alt+Suppr inactif, causes TCC expliquées en français et en
  anglais.
- **Dans la construction macOS (`agent-macos.yml`)** : `cargo-zigbuild clippy -D warnings` pour
  x86_64 et arm64 (seul endroit où le code `cfg(target_os = "macos")` est analysé), compilation,
  binaire universel, **aucun framework lié** (`finalize.sh`).
- **Non vérifié en CI** : tout appel réel à macOS (aucun runner macOS).

## Ce qui reste à prouver (recette sur un Mac)

MacBook Air M5, macOS 27.2.1 : procédure exacte au § 10 de `docs/exploitation/agent-macos.md`
(processus responsable et autorisations, prise en main, clavier AZERTY, souris, double clic,
glisser, molette, deux écrans, deux techniciens, consentement `ask`/`notify`/`none`, presse-papiers
dans les deux sens, changement d'utilisateur, fenêtre de connexion, cadence et charge mesurées).

## Limites assumées et suites possibles

- Fenêtre de connexion et écran verrouillé d'un autre compte : non capturés.
- Cadence limitée par une capture par appel (`SCScreenshotManager`) ; suite : `SCStream`.
- Image en points (pas en pleine définition Retina) ; tuiles JPEG, pas de H.264 (VideoToolbox).
- Touches multimédia (volume, lecture) : ce sont des événements système sur un Mac, non injectés ;
  Verr. Maj : l'état est celui du poste.
- macOS peut redemander périodiquement de confirmer l'enregistrement de l'écran (« continuer à
  autoriser ») *(à confirmer en recette)*.
- L'autorisation est liée à l'identité de signature du binaire : agent non signé → à redonner après
  chaque mise à jour ; signé par le certificat interne (ADR 0017) → gardée.
