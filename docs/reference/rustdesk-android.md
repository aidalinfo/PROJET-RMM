# Note d'étude : le client Android de RustDesk (capture, entrées, cycle de vie)

- **Objet** : documenter comment RustDesk voit et pilote un téléphone Android, avant d'écrire l'agent
  Android du lot 13 (ADR 0020, CDC §4.2).
- **Arbre étudié** : `github.com/rustdesk/rustdesk`, commit `e78e6ab0eeff817f3d429bb238ca72c8975c8210`
  (date du commit : 2026-11-30), cloné le 01/12/2026, hors du dépôt.
- **Licence de RustDesk** : AGPL-3.0 (fichier `LICENCE` à la racine de l'arbre).
- **Règle N2** : cette note décrit un mécanisme. **Aucun code de RustDesk n'est repris** dans le
  produit. Les seuls identifiants cités sont des noms de classes, de méthodes et d'API Android, ou des
  noms de fonctions qui servent à retrouver une source.

## Conventions de citation

Chemins relatifs à la racine de l'arbre de RustDesk. Pour raccourcir :

- `K/` = `flutter/android/app/src/main/kotlin/com/carriez/flutter_hbb/`
- `M/` = `flutter/android/app/src/main/` (manifeste et ressources)

Toutes les lignes ont été relevées dans l'arbre au commit indiqué, pas supposées.

## Vue d'ensemble

L'application Android de RustDesk est une interface Flutter. Le cœur est la bibliothèque Rust de
RustDesk, chargée par JNI (`System.loadLibrary`, `flutter/android/app/src/main/kotlin/ffi.kt:12`).
Trois composants Kotlin font le lien avec le système :

| Composant | Rôle |
|---|---|
| `MainService` (`K/MainService.kt`) | Service de premier plan. Démarre le serveur Rust, tient la `MediaProjection`, pousse les images vers Rust, reçoit les entrées de Rust et les relaie, affiche les notifications. |
| `InputService` (`K/InputService.kt`) | `AccessibilityService`. Injecte gestes, actions globales et texte. |
| `PermissionRequestTransparentActivity` (`K/PermissionRequestTransparentActivity.kt`) | Activité transparente qui affiche le dialogue de consentement de `MediaProjection` et passe le résultat au service. |

Le commentaire d'en-tête de `MainService` et d'`InputService` indique qu'ils s'inspirent de droidVNC-NG
(`K/MainService.kt:9`, `K/InputService.kt:6`).

## 1. Capture de l'écran

### Consentement

- La demande passe par l'activité transparente. Sur Android 14 et plus (API 34,
  `UPSIDE_DOWN_CAKE`), elle appelle `createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())` ;
  avant, `createScreenCaptureIntent()` sans argument (`K/PermissionRequestTransparentActivity.kt:20-30`).
  **L'écran entier est donc imposé** : le choix « une seule application » n'est pas proposé.
- Si l'utilisateur accepte, l'activité relance `MainService` avec l'intent de résultat, par
  `startForegroundService` (`K/PermissionRequestTransparentActivity.kt:36-66`). En cas de refus, elle
  renvoie un code d'échec à l'appelant (`:42-48`).
- Le service obtient la projection par `getMediaProjection(RESULT_OK, intent)` et enregistre un
  `MediaProjection.Callback` (`K/MainService.kt:471-498`).

### Service de premier plan et son type

- Le manifeste déclare `MainService` avec `foregroundServiceType="specialUse|mediaProjection|microphone"`
  et la propriété `PROPERTY_SPECIAL_USE_FGS_SUBTYPE` (`M/AndroidManifest.xml:91-99`). Le texte de
  justification dit que le service garde l'hôte joignable « sans démarrer la capture avant
  l'approbation de l'utilisateur » (`M/res/values/strings.xml:4`).
- Le type est **calculé à chaque mise à jour** : `specialUse` en permanence sur Android 14+, auquel
  s'ajoutent `mediaProjection` puis `microphone` seulement quand ils sont actifs
  (`K/MainService.kt:871-885`). Changer de type = rappeler `startForeground` avec la nouvelle
  combinaison ; une `SecurityException` remet l'état précédent (`:895-921`).
- C'est ce mécanisme qui permet de **rester joignable sans capturer** : le service tourne en
  `specialUse`, et ne passe en `mediaProjection` qu'après le consentement (`:463`).

### Surface de capture et format

- La surface est un `ImageReader` en `PixelFormat.RGBA_8888`, 4 images en file, à la taille calculée
  (`K/MainService.kt:397-403`). À chaque image : `acquireLatestImage()`, plan 0, `ByteBuffer` passé
  tel quel à Rust (`:404-416`).
- L'affichage virtuel est créé par `createVirtualDisplay` avec `VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR`
  (`K/MainService.kt:743-747`).
- Un chemin d'encodage `MediaCodec` VP9 côté Kotlin existe (`:720-731`, `:798-815`) mais il est
  **désactivé** (`useVP9 = false`, `:205`) et sa sortie n'est envoyée nulle part (`:787`). Ce n'est
  pas le mécanisme en service.

### Réutilisation de la projection (un consentement pour plusieurs connexions)

- Sur API > 33, le service **garde l'affichage virtuel** entre deux connexions
  (`reuseVirtualDisplay`, `K/MainService.kt:208`) : à l'arrêt de la capture, il détache la surface
  par `setSurface(null)` au lieu de libérer l'affichage (`:640-647`) ; à la reprise, il appelle
  `resize` puis `setSurface` sur l'affichage existant (`:735-741`). Le commentaire dit que c'est pour
  éviter le dialogue de consentement à chaque connexion (`:734`).
- Si la projection s'arrête (l'utilisateur l'arrête depuis la barre d'état, par exemple), le rappel
  `onStop` coupe la capture et remet l'état « pas prêt » (`K/MainService.kt:435-448`).
- Si `createVirtualDisplay` échoue ou lève une `SecurityException` (jeton déjà consommé), le service
  libère tout et **redemande le consentement** par l'activité transparente (`:756-772`, `:373-382`).

### Résolution, échelle, rotation

- Taille de l'écran : `maximumWindowMetrics` sur Android 11+, `getRealMetrics` avant ; largeur et
  hauteur permutées selon l'orientation (`K/MainService.kt:279-307`).
- Demi-échelle : si elle est demandée et qu'un côté dépasse `MAX_SCREEN_SIZE` (1200 px, `:59`),
  largeur, hauteur et densité sont divisées par 2 (`:309-316`).
- Le côté Rust demande la demi-échelle seulement en **encodage logiciel** et si l'option est active
  (`src/server/video_service.rs:1228-1237`) ; il relance le flux si l'échelle a changé (`:1238-1245`).
- Quand la taille change (rotation), le service arrête et relance la capture, et prévient Rust
  (`refreshScreen`) (`K/MainService.kt:317-329`). La rotation passe par `onConfigurationChanged`
  (`:368-371`).
- Rust lit taille et échelle par un appel JNI vers `MainService` (`rustGetByName("screen_size")`,
  `K/MainService.kt:98-106`, lu par `libs/scrap/src/common/android.rs:171-184`). Les débits sont
  corrigés du carré de l'échelle (`libs/scrap/src/common/android.rs:158-168`).

### Cadence

Aucune limite de cadence côté Kotlin : une image est poussée à chaque `onImageAvailable`, c'est-à-dire
quand le système recompose l'écran. Côté Rust, une image plus vieille que 100 ms est ignorée
(`libs/scrap/src/android/ffi.rs:35`, `:80-83`). Le commentaire de `take` note qu'Android n'envoie une
image que lorsque l'écran change (`:85-86`).

## 2. Transport des images vers le cœur Rust

- **Sens Kotlin → Rust** : fonctions `external` de l'objet `FFI` (`flutter/android/app/src/main/kotlin/ffi.kt:10-33`),
  implémentées en Rust sous les noms `Java_ffi_FFI_*` :
  - `onVideoFrameUpdate(ByteBuffer)` : lit l'adresse et la capacité du **tampon direct** et copie les
    octets dans un tampon partagé (`libs/scrap/src/android/ffi.rs:112-124`) ;
  - `setFrameRawEnable("video", bool)` : ouvre ou ferme ce tampon (`:161-178`), appelé au début et à
    la fin de la capture (`K/MainService.kt:613`, `:636`) ;
  - `init(Context)` : garde la `JavaVM` et une référence globale sur `MainService` (`ffi.rs:180-196`) ;
  - `startServer(...)` : démarre le serveur Rust dans un fil (`src/flutter_ffi.rs:3079-3105`), appelé
    dans `MainService.onCreate` (`K/MainService.kt:256`).
- **Tampon partagé** : la dernière image gagne. `update` remplace le contenu, `take` le cède s'il est
  frais (`libs/scrap/src/android/ffi.rs:38-94`). Le capteur Rust renvoie `WouldBlock` quand il n'y a
  rien (`libs/scrap/src/common/android.rs:37-48`).
- **Format** : RGBA ; la largeur de ligne est déduite de la taille du tampon divisée par la hauteur
  (`libs/scrap/src/common/android.rs:58-69`, `:89-91`). Ce calcul absorbe le remplissage de fin de
  ligne d'`ImageReader`.
- **Qui encode** : Rust. La conversion RGBA → YUV est dans `libs/scrap/src/common/convert.rs:64-74`.
  Pour le matériel, Kotlin envoie la liste des codecs (`MediaCodecList`) à Rust par `setCodecInfo`
  (`K/MainActivity.kt:906-982`), et l'encodeur Rust choisit un encodeur `mediacodec` d'après cette
  liste (`libs/scrap/src/common/hwcodec.rs:285-300`).
- **Sens Rust → Kotlin** : Rust appelle des méthodes de `MainService` par JNI, avec un fil attaché en
  démon (`attach_current_thread_as_daemon`) et la référence globale gardée à l'`init`
  (`libs/scrap/src/android/ffi.rs:283-325`). Les méthodes appelées sont annotées `@Keep`
  (`K/MainService.kt:66-115`). Le type de pointeur passe en entier et non en chaîne pour éviter un
  débordement de la table des références locales (`ffi.rs:264-265`, `:289`).
  - `rustPointerInput(kind, mask, x, y)` : souris ou toucher ;
  - `rustKeyEventInput(bytes)` : l'événement clavier **sérialisé en protobuf**, décodé côté Kotlin avec
    les classes générées depuis le même `.proto` (`K/InputService.kt:35-37`, `:448` ;
    `flutter/android/app/build.gradle:68-70`, `:134`) ;
  - `rustGetByName` / `rustSetByName` : canal générique par nom (`screen_size`, `is_start`,
    `add_connection`, `stop_capture`, `half_scale`…) avec des arguments JSON (`K/MainService.kt:97-184`).

## 3. Injection des entrées

### Service d'accessibilité

- Déclaré dans le manifeste avec `BIND_ACCESSIBILITY_SERVICE` et non exporté (`M/AndroidManifest.xml:48-61`).
- Configuration : `canPerformGestures`, `canRetrieveWindowContent`, événements `typeWindowsChanged`
  seulement (`M/res/xml/accessibility_service_config.xml:1-7`). `onAccessibilityEvent` ne fait rien
  (`K/InputService.kt:774-775`).
- À la connexion du service : drapeaux `FLAG_RETRIEVE_INTERACTIVE_WINDOWS`, plus
  `FLAG_INPUT_METHOD_EDITOR` sur Android 13+ (`K/InputService.kt:777-787`).
- L'instance se publie dans un champ statique ; « le service est ouvert » = ce champ est non nul
  (`K/InputService.kt:76-80`). L'état est remonté à Rust (`setInputServiceOpen`) et à l'interface
  (`:82-92`), y compris à la déconnexion du service (`:797-808`).
- Côté Rust, les événements souris et toucher sont **ignorés** si la permission clavier/souris du
  contrôleur est coupée (`src/server/connection.rs:3267-3271`, `:3311-3315`).

### Construction des gestes

- Le contrôleur envoie un **masque bouton + phase** et une position. Les coordonnées reçues sont
  multipliées par l'échelle de capture avant d'être injectées (`K/InputService.kt:128-132`).
- **Glisser** : bouton gauche enfoncé → début d'un `Path` (`K/InputService.kt:143-156`, `:341-351`) ;
  chaque déplacement envoie un morceau de trait. Sur Android 8+, le trait est **continué** :
  `StrokeDescription(..., willContinue = true)` puis `continueStroke`, la durée de chaque morceau
  étant le temps réel écoulé (`:353-411`). Le relâchement termine le trait (`willContinue = false`)
  (`:435-444`). Avant Android 8, un seul trait est envoyé à la fin (`:413-433`).
- **Toucher simple** : c'est le même chemin, un trait très court.
- **Appui long** : au bouton gauche enfoncé, une minuterie de `getTapTimeout() + getLongPressTimeout()`
  (`K/InputService.kt:103-104`) envoie un morceau de trait sur place si le pointeur n'a pas bougé de
  plus de 8 px (`:133-139`, `:144-152`). Le bouton droit produit aussi un appui long de cette durée
  (`:174-177`, `:336-339`).
- **Molette** : chaque cran devient un court balayage vertical de 90 px en 50 ms, mis en file et
  envoyé un par un (`K/InputService.kt:58-61`, `:211-234`, `:299-319`).
- **Toucher natif** (contrôleur tactile) : trois phases de panoramique, début, mise à jour (relative),
  fin, sur le même mécanisme de trait (`K/InputService.kt:275-297`) ; Rust les relaie depuis les
  `TouchEvent` du protocole (`src/server/connection.rs:3316-3343`).

### Actions globales

- Retour : bouton « précédent » de la souris → `performGlobalAction(GLOBAL_ACTION_BACK)`
  (`K/InputService.kt:179-182`).
- Accueil et Récents : bouton du milieu. Appui court → `GLOBAL_ACTION_HOME` ; maintenu plus de 200 ms
  → `GLOBAL_ACTION_RECENTS` (`K/InputService.kt:72`, `:184-203`).
- Touche Marche/Arrêt → `GLOBAL_ACTION_POWER_DIALOG` (`K/InputService.kt:548-557`). Touches de volume
  → `AudioManager` (`:522-546`).
- **Pas** de `GLOBAL_ACTION_NOTIFICATIONS` : le volet des notifications n'a pas de commande dédiée.

### Saisie de texte

- **Android 13+** : grâce à `FLAG_INPUT_METHOD_EDITOR`, le service obtient une connexion de saisie
  (`getInputMethod().getCurrentInputConnection()`) et y envoie le texte par `commitText`, ou la touche
  par `sendKeyEvent` (`K/InputService.kt:483-500`). C'est une vraie frappe dans le champ actif.
- **Avant Android 13** : le service cherche le nœud éditable qui a le focus (focus de saisie, focus
  d'accessibilité, enfants, racine de la fenêtre active) (`K/InputService.kt:605-654`). Il recopie son
  texte et sa sélection dans un `EditText` caché, y joue la touche (`onKeyDown`/`onKeyUp`) ou insère
  le texte, puis réécrit le résultat dans le nœud par `ACTION_SET_TEXT` et `ACTION_SET_SELECTION`
  (`:656-771`). L'`EditText` caché est créé à la connexion du service (`:788-791`).
- Le texte arrive soit en séquence, soit caractère par caractère en mode clavier « Legacy »
  (`K/InputService.kt:456-467`).

### Limites constatées dans le code

- Le geste en cours est un seul trait : pas de multipoint (pas de pincement).
- La molette ne fait que des balayages verticaux ; un cran horizontal est ignoré
  (`K/InputService.kt:212-217`), et rien n'est fait près du haut de l'écran (`:218-220`).
- Avant Android 13, la saisie dépend de ce que le champ expose à l'accessibilité ; elle peut échouer
  sur des champs personnalisés (la boucle essaie plusieurs nœuds, `:505-516`).

## 4. Cycle de vie

### Démarrage

- Normalement, l'utilisateur ouvre l'application et active le partage ; l'interface prévient que le
  service va démarrer (`flutter/lib/models/server_model.dart:416-437`), puis demande le consentement de
  capture (`K/MainActivity.kt:293-303`).
- **Au démarrage du téléphone** : un `BroadcastReceiver` écoute `BOOT_COMPLETED`
  (`M/AndroidManifest.xml:36-46`). Il ne fait rien si l'option « démarrer au boot » est coupée, ou si
  l'exemption d'optimisation de batterie **et** la permission de superposition ne sont pas accordées
  (`K/BootReceiver.kt:22-33`). Sinon il lance `MainService` en premier plan (`:35-44`). Sans intent de
  résultat, le service affiche alors le dialogue de consentement (`K/MainService.kt:350-363`) : le
  démarrage au boot **ne contourne pas** le consentement.
- L'interface active l'option en demandant ces deux permissions (`flutter/lib/mobile/pages/settings_page.dart:618-647`).

### Maintien en arrière-plan

- Service de premier plan en `specialUse` permanent (voir §1).
- `onStartCommand` renvoie `START_NOT_STICKY` : le commentaire explique qu'un service relancé
  automatiquement perdrait le contrôle (`K/MainService.kt:365`).
- Si l'utilisateur ferme l'application depuis les Récents, le service ferme les sessions sortantes
  mais continue de servir les connexions entrantes (`K/MainService.kt:268-276`).
- Option « garder le service en arrière-plan » = exemption d'optimisation de batterie
  (`flutter/lib/mobile/pages/settings_page.dart:583-594`).
- Une bulle flottante optionnelle (`FloatingWindowService`) en `TYPE_APPLICATION_OVERLAY`, qui exige
  `SYSTEM_ALERT_WINDOW` (`K/FloatingWindowService.kt:151-161`, `M/AndroidManifest.xml:20`). Elle peut
  porter `FLAG_KEEP_SCREEN_ON` selon l'option « garder l'écran allumé » (`K/FloatingWindowService.kt:167-174`, `:380-390`).

### Écran éteint ou verrouillé

- Si l'écran n'est pas interactif, un appui gauche (ou un toucher) **n'est pas injecté** : il prend un
  verrou de réveil `ACQUIRE_CAUSES_WAKEUP` de 5 s pour rallumer l'écran (`K/MainService.kt:68-77`,
  `:189-190`).
- Le canal de notification est en `VISIBILITY_PRIVATE` sur l'écran verrouillé (`K/MainService.kt:829`).
- Rien dans le code ne déverrouille l'appareil : la saisie du code reste à l'utilisateur.

### Notification

- Notification permanente du service, qui ouvre l'application au toucher (`K/MainService.kt:839-869`),
  sur un canal `IMPORTANCE_HIGH` (`:817-836`).
- Sur Android 13+, l'interface demande `POST_NOTIFICATIONS` avant de démarrer le service
  (`flutter/lib/models/server_model.dart:350-362`).

### Arrêt

- « Arrêter le service » (avec avertissement, `flutter/lib/models/server_model.dart:379-402`) appelle
  `MainService.destroy()` : arrêt de la capture, libération de l'affichage virtuel et de la projection,
  `stopForeground`, `stopSelf` (`K/MainService.kt:673-692`).
- L'arrêt de la capture seule ferme le tampon Rust, détache ou libère l'affichage, ferme l'`ImageReader`
  **avant** de libérer la surface (ordre imposé, ticket cité en commentaire, `:648-663`).
- Couper l'entrée appelle `disableSelf()` sur le service d'accessibilité (`K/MainActivity.kt:361-371`).

## 5. Consentement à l'arrivée d'une connexion

- Rust signale la connexion à `MainService` par `add_connection` (JSON), que l'interface soit affichée
  ou non (`src/flutter.rs:1539-1550`).
- Connexion **non autorisée** : notification de priorité maximale « Do you accept? »
  (`K/MainService.kt:130-137`, `:923-939`). Les boutons Accepter/Refuser de la notification sont
  **commentés** (`:934-936`) : l'utilisateur doit ouvrir l'application.
- Dans l'application, un dialogue Refuser / Accepter (`flutter/lib/models/server_model.dart:574`,
  `:602-617`, `:635-676`). « Accepter » est masqué si le mode d'approbation est « mot de passe »
  seulement (`:669-670`).
- Sur acceptation : réponse au cœur Rust, puis **démarrage de la capture** seulement à ce moment
  (`flutter/lib/models/server_model.dart:687-695`). Connexion déjà autorisée (mot de passe) : la capture
  démarre directement (`K/MainService.kt:130-134`).
- **Délai** : aucun délai d'acceptation propre n'a été relevé. La seule coupure est celle de la
  connexion sans réception depuis 30 s (`src/server/connection.rs:1221-1225`, `:511`).

## 6. Permissions et paramètres restreints d'Android 13+

- Permissions du manifeste (`M/AndroidManifest.xml:6-20`) : `INTERNET`, `ACCESS_NETWORK_STATE`,
  `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE` et ses types `MEDIA_PROJECTION`, `MICROPHONE`,
  `SPECIAL_USE`, `RECORD_AUDIO`, `WAKE_LOCK`, `RECEIVE_BOOT_COMPLETED`, `SYSTEM_ALERT_WINDOW`,
  `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`. Les permissions de stockage externe sont retirées
  (`tools:node="remove"`, `:6-8`).
- Niveaux d'API : `minSdkVersion 22`, `targetSdkVersion 36` (`flutter/android/app/build.gradle:103-104`).
- **Guidage vers l'accessibilité** : un dialogue explique qu'il faut activer « RustDesk Input » dans
  les services installés, puis ouvre `ACTION_ACCESSIBILITY_SETTINGS` (`flutter/lib/models/server_model.dart:907-932`,
  textes `src/lang/en.rs:84-85`). L'ouverture se fait sans nom de paquet pour cet écran
  (`K/common.kt:97-109`).
- **Paramètres restreints (Android 13+)** : **rien** dans l'arbre. Aucune chaîne, aucun écran ne
  mentionne « Allow restricted settings ». L'utilisateur qui installe l'APK par fichier découvre le
  blocage seul.

## 7. Mise à jour de l'application

Il n'y a **pas d'installateur intégré** sur Android : pas de `REQUEST_INSTALL_PACKAGES` dans le
manifeste, pas de `PackageInstaller` dans les sources. Quand une version plus récente est connue,
l'écran d'accueil affiche un bandeau qui **ouvre la page de téléchargement** du site
(`flutter/lib/mobile/pages/connection_page.dart:121-146`). La vérification au démarrage est une option
(`flutter/lib/mobile/pages/settings_page.dart:653-660`).

## Ce que nous retenons pour notre agent

1. **Cœur Rust par JNI, Kotlin mince.** Même découpage : Kotlin pour ce que seul Android sait faire
   (projection, accessibilité, service de premier plan, consentement), Rust pour la connexion, le
   protocole et l'encodage. Pour nous : `rmm-protocol` et les tuiles JPEG de `rmm-desktop`, avec la
   même poignée de main que les autres agents (ADR 0020, esquisse technique).
2. **Images par `ImageReader` RGBA_8888 et tampon direct**, copiées côté Rust dans un tampon « la
   dernière gagne », avec une largeur de ligne déduite de la taille du tampon. C'est simple et évite
   une copie Java. Notre encodeur JPEG (repli déjà en service sur les autres OS) consomme ce tampon.
3. **Imposer l'écran entier** avec `MediaProjectionConfig.createConfigForDefaultDisplay()` sur
   Android 14+. RustDesk le fait déjà ; cela règle le défaut relevé sur émulateur (« A single app »
   proposé par défaut, `prototypes/android-spike/README.md`).
4. **Un consentement pour la durée de la projection**, pas pour chaque connexion : garder l'affichage
   virtuel et détacher la surface entre deux sessions, redemander le consentement seulement si la
   projection s'arrête ou si le jeton est refusé. Cela rejoint la décision du commanditaire (le
   téléphone reste relié) sans contourner le consentement du système.
5. **Service de premier plan `specialUse` au repos**, `mediaProjection` ajouté seulement pendant la
   capture. C'est ce qui permet d'être « relié en permanence au relais » (décision du 01/12/2026) sans
   capturer.
6. **Gestes continus** (`continueStroke`, durée = temps réel), appui long par minuterie avec seuil de
   déplacement, actions globales pour Retour, Accueil, Récents.
7. **Saisie** : `FLAG_INPUT_METHOD_EDITOR` et `commitText` sur Android 13+ (vraie frappe) ;
   `ACTION_SET_TEXT` en repli pour les versions plus anciennes.
8. **Démarrage au boot sans contourner le consentement**, ordre d'arrêt de la capture (fermer
   l'`ImageReader` avant la surface), et réveil de l'écran éteint par verrou plutôt que par geste.

## Ce que nous faisons différemment

1. **Paramètres restreints d'Android 13+** : RustDesk ne guide pas. Notre agent, distribué par APK
   servi par le serveur (ADR 0020), **doit** détecter le refus et conduire l'utilisateur jusqu'à
   « Autoriser les paramètres restreints », écran par écran. C'est le risque principal relevé sur
   émulateur.
2. **Superpositions** : pas de bulle en `TYPE_APPLICATION_OVERLAY` ni de `SYSTEM_ALERT_WINDOW`. Ce
   qui doit s'afficher par-dessus (bandeau « session en cours », bouton d'arrêt) passe par
   `TYPE_ACCESSIBILITY_OVERLAY`, accordé par le service d'accessibilité déjà actif : une permission de
   moins à demander.
3. **Commandes explicites** pour Retour, Accueil, Récents et Notifications : un contrôle nouveau du
   protocole (ajout compatible, ADR 0020) plutôt que des boutons de souris détournés. Nous ajoutons
   `GLOBAL_ACTION_NOTIFICATIONS`, que RustDesk n'expose pas et que notre prototype a validé.
4. **Consentement à la connexion** : accepter doit être possible depuis la notification elle-même
   (actions de notification, ou activité plein écran), sans ouvrir l'application ; avec un **délai
   d'expiration** côté agent, que RustDesk n'a pas. Le refus et l'expiration remontent à la console
   (journal d'audit).
5. **Mise à jour** : poussée par la console et installée par `PackageInstaller`, avec confirmation de
   l'utilisateur tant que `setRequireUserAction` n'est pas validé par un test réel (décision du
   commanditaire). RustDesk se contente d'un lien vers son site.
6. **Pas d'audio, pas de presse-papiers, pas de transfert de fichiers** dans le premier lot : le
   périmètre de l'ADR 0020 est la vue et le contrôle. Les types `microphone` et l'enregistrement audio
   de RustDesk ne nous concernent pas.
7. **Ce que notre prototype a déjà montré** (émulateur Android 15, `prototypes/android-spike/README.md`) :
   capture, toucher, balayage, appui long, Retour, Accueil et texte par `ACTION_SET_TEXT` fonctionnent ;
   6 à 12 images/s avec un JPEG logiciel en 540×1200. Les mesures sur Pixel et Samsung réels restent
   un critère du lot 13.

## Sources relevées (commit `e78e6ab0eeff817f3d429bb238ca72c8975c8210`)

Kotlin (`K/` = `flutter/android/app/src/main/kotlin/com/carriez/flutter_hbb/`) :

- `flutter/android/app/src/main/kotlin/ffi.kt:10-33`
- `K/MainService.kt:9, 59, 66-115, 97-184, 189-190, 205, 208, 256, 268-276, 279-332, 350-363, 365, 368-371, 373-382, 397-420, 435-448, 463, 471-498, 613, 636, 640-647, 648-663, 673-692, 720-731, 734-772, 787, 798-815, 817-869, 871-921, 923-939`
- `K/InputService.kt:6, 35-37, 58-61, 72, 76-92, 103-104, 128-139, 143-156, 174-203, 211-234, 275-319, 336-351, 353-444, 448, 456-467, 483-500, 505-516, 522-557, 605-771, 774-808`
- `K/PermissionRequestTransparentActivity.kt:20-30, 36-66`
- `K/BootReceiver.kt:22-44`
- `K/MainActivity.kt:293-303, 361-371, 906-982`
- `K/FloatingWindowService.kt:151-161, 167-174, 380-390`
- `K/common.kt:97-109`

Manifeste et ressources (`M/` = `flutter/android/app/src/main/`) :

- `M/AndroidManifest.xml:6-20, 36-46, 48-61, 91-99`
- `M/res/xml/accessibility_service_config.xml:1-7`
- `M/res/values/strings.xml:4`
- `flutter/android/app/build.gradle:68-70, 103-104, 134`

Rust :

- `libs/scrap/src/android/ffi.rs:35, 38-94, 112-124, 161-196, 264-265, 283-325`
- `libs/scrap/src/common/android.rs:37-48, 58-69, 89-91, 158-184`
- `libs/scrap/src/common/convert.rs:64-74`
- `libs/scrap/src/common/hwcodec.rs:285-300`
- `src/flutter_ffi.rs:3079-3105`
- `src/flutter.rs:1539-1550`
- `src/server/video_service.rs:1228-1245`
- `src/server/connection.rs:511, 1221-1225, 3267-3271, 3311-3343`
- `src/lang/en.rs:84-85`

Dart (interface Flutter) :

- `flutter/lib/models/server_model.dart:350-362, 379-437, 574, 602-617, 635-676, 687-695, 907-932`
- `flutter/lib/mobile/pages/settings_page.dart:583-594, 618-647, 653-660`
- `flutter/lib/mobile/pages/connection_page.dart:121-146`
