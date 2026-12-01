# Prototype jetable : prise en main d'un téléphone Android (ADR 0020)

**Ce n'est pas un composant du produit.** Ce prototype sert au test réel de l'ADR 0020 : vérifier
sur un vrai système qu'une application tierce peut voir et piloter l'écran d'un téléphone Android,
et mesurer ce que cela demande à l'utilisateur. Il ne parle ni à la passerelle ni au relais, n'a pas
de tests et n'est construit par aucun workflow. Si N8 est rouvert, l'agent Android s'écrira à part,
avec son cœur en Rust (ADR 0020, esquisse technique) ; ce code ne sera pas repris tel quel.

Écrit d'après la documentation Android seulement (`MediaProjection`, `AccessibilityService`),
sans consulter le code de RustDesk ni de MeshCentral (N2). Les écrans suivent la maquette « Agent
Android » de Claude Design (projet `e6b058eb-9d51-4d21-aa27-926b8e0a04e7`, écrans 3a à 3f), avec les
polices et pictogrammes du système (ni Geist ni Material Symbols).

## Ce qu'il fait

| Écran de la maquette | Dans le prototype |
|---|---|
| 3a Enrôlement et autorisations | `MainActivity` : notifications, demandes en plein écran, service d'accessibilité. Pas d'enrôlement : « Prototype · non enrôlé ». |
| 3b Accueil | `MainActivity` : nom et modèle de l'appareil, batterie, stockage, réseau, correctif de sécurité (orange au-delà de 90 jours), « Demander de l'aide », dernières sessions. Pas de code de session : le téléphone enrôlé est relié au relais, qui sait déjà à quel appareil parler. |
| 3c Demande de prise en main | `RequestActivity` : plein écran, même verrouillé, Autoriser / Voir seulement / Refuser, refus automatique après 30 s. |
| 3d Autorisation de capture | Dialogue système `MediaProjection`, écran entier imposé sur Android 14+ ; aide du prototype affichée dessous. |
| 3e Pendant la session | `SessionOverlay` : bordure rouge, point de toucher du technicien, bulle déplaçable (repliée : initiales ; dépliée : Arrêter, Pause contrôle, Replier, message du technicien) ; notification persistante avec « Arrêter ». |
| 3f Fin de session | `EndActivity` : durée, qui a terminé, gestes et textes comptés, accès coupés, « Votre problème est-il résolu ? ». |

- `ControlService` : service d'accessibilité, **seul composant résident**. Il sert le visualiseur, lance
  la demande et porte les superpositions (`TYPE_ACCESSIBILITY_OVERLAY`), puis injecte les gestes
  (`dispatchGesture`), les actions globales (`performGlobalAction`) et le texte (`ACTION_SET_TEXT`).
- `CaptureService` : service de premier plan (`mediaProjection`), capture à la moitié de la
  définition, JPEG qualité 60, au plus 15 images/s.
- `ViewerServer` : page du technicien et flux MJPEG sur **127.0.0.1:8765 du téléphone uniquement** ;
  on y accède depuis le poste par `adb forward`, jamais par le réseau. Il tient lieu de relais : le
  technicien y saisit son nom et envoie sa demande ; il peut écrire un message à l'utilisateur et
  terminer la session.

Écarts assumés avec la maquette : pas de code de session sur l'accueil (le téléphone enrôlé est
relié au relais, la demande lui parvient sans code) ; pas de ligne « Affichage par-dessus » (les superpositions
d'accessibilité n'en ont pas besoin) ; pas de « Session enregistrée » (rien n'est enregistré) ; pas
d'organisation, d'adresse du technicien ni de liste des actions effectuées, que seul le serveur du
produit connaîtrait. « Voir seulement » exige quand même le service d'accessibilité, puisque c'est lui
qui reçoit la demande.

## Construire et lancer (poste avec le SDK Android, sans Gradle)

```sh
./build.sh                                   # build/rmm-spike.apk, signé par la clé de débogage
adb install -r build/rmm-spike.apk
adb shell am start -n fr.pulsemyit.rmm.spike/.MainActivity
# Sur le téléphone : accorder les autorisations (3a)
adb forward tcp:8765 tcp:8765
open http://127.0.0.1:8765/                  # nom, « Demander » ; puis clic = toucher, glisser = balayage
```

Variables : `ANDROID_SDK_ROOT` (défaut Homebrew), `BUILD_TOOLS` (34.0.0), `PLATFORM` (android-34),
`JAVA_HOME` (openjdk@17), `OUT`.

## Résultats sur émulateur

Émulateur `phone35` : Android 15 (API 35), image Google APIs + Play Store, arm64, 1080×2400, sur Mac
Apple Silicon (lancé avec `-memory 2048 -cores 2`). **Un émulateur ne remplace pas le test sur Pixel
et Samsung réels prévu par l'ADR**, en particulier pour la cadence, le CPU et la batterie.

### Premier essai (30/11/2026)

| Point | Résultat |
|---|---|
| Capture `MediaProjection` | Fonctionne. Sans configuration, le dialogue propose **« A single app » par défaut** : il faut choisir « Entire screen ». |
| Consentement | Un dialogue système à chaque partage (« Start recording or casting… »), puis l'icône de diffusion dans la barre d'état. |
| Toucher, balayage, appui long | Fonctionnent (`dispatchGesture`) : tiroir d'applications ouvert, recherche touchée. |
| Retour, Accueil | Fonctionnent (`performGlobalAction`). |
| Texte | Fonctionne dans le champ actif (`ACTION_SET_TEXT`) ; pas de frappe touche par touche. |
| Installation par `adb install` | L'accessibilité s'active sans blocage (avertissement « full control » seulement). |
| Installation par le gestionnaire de fichiers | 1) « Installer des applis inconnues » à autoriser pour la source ; 2) **Play Protect** propose d'envoyer l'APK à Google (« Install without scanning » caché sous « More details ») ; 3) **accessibilité refusée** : « App was denied access … restricted permission ». Déblocage : fiche de l'app → ⋮ → « Allow restricted settings » (sans code ici, l'émulateur n'ayant pas de verrouillage), puis l'accessibilité s'active. |
| Veille puis réveil | Le partage survit ; la capture reprend au réveil. |
| Cadence | 6 à 12 images/s pendant des balayages, encodage JPEG logiciel de 58 à 72 ms par image (540×1200). |
| Charge | 17 à 20 % d'un cœur en continu, pics à 87 % ; mémoire 146 Mo RSS, 21 Mo PSS. |
| Latence d'une commande | 15 à 95 ms par requête (boucle locale via `adb forward`), une pointe à 750 ms pendant un pic CPU. |

### Parcours de la maquette (01/12/2026), avec un code de verrouillage

| Point | Résultat |
|---|---|
| Écouteur avant capture | Le service d'accessibilité sert le visualiseur dès son activation et reçoit la demande avant toute capture. |
| Demande, téléphone déverrouillé | L'écran de demande s'ouvre depuis l'arrière-plan (`BAL_ALLOW_PERMISSION` dans le journal système), avec en plus une notification en bandeau. |
| Demande, écran éteint et verrouillé | L'écran s'allume et la demande s'affiche **par-dessus l'écran verrouillé**. « Autoriser » fait saisir le code, puis ouvre le dialogue de capture. |
| Notification plein écran | Autorisée d'emblée (`canUseFullScreenIntent`) pour une installation par `adb` ; à vérifier après installation par fichier ou par Google Play. |
| Refus automatique | Après 30 s sans réponse, la demande est refusée et l'écran se ferme. |
| `createConfigForDefaultDisplay()` | **Impose l'écran entier** : « A single app » est grisé (« RMM spike has disabled this option »). |
| Aide sous le dialogue système | La superposition d'accessibilité s'affiche bien sous le dialogue de capture. |
| Superpositions de session | Bordure, bulle et point de toucher, sans permission « affichage par-dessus ». **Ils apparaissent dans le flux du technicien.** |
| Pause contrôle, vue seule | Les commandes du technicien sont refusées (`paused`, `view_only`). |
| Message du technicien | Affiché dans la bulle, qui se déplie. |
| Verrouillage pendant la session | **La session continue** : le technicien voit l'écran verrouillé, ses notifications et l'adresse du compte. Le clavier du code est protégé : écran noir dans le flux. |
| Fin de session | Par le technicien, par la bulle ou par la notification : partage arrêté, contrôle refusé, récapitulatif 3f. |
| Mémoire du poste | L'émulateur limité à 2 Go a tenu toute la séance (il avait été tué la veille, lancé sans limite). |

## Ce qu'il reste à jouer sur téléphones réels

Parcours complet par un utilisateur non technicien, au téléphone, après une installation par fichier
(« Allow restricted settings » avec code de verrouillage) ; Samsung One UI (menus différents) ;
appel entrant pendant la session ; 15 minutes de batterie ; soumission Google Play ; comportement
attendu au verrouillage (couper la session, ou la mettre en pause).
