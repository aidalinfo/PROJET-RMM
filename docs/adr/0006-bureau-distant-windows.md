# ADR 0006 — Bureau distant Windows : processus assistant `SYSTEM`, DXGI/GDI, H.264 Media Foundation

- **Statut** : accepté (vérifié à la compilation ; recette réelle à faire : `docs/recette/lot4-bureau-distant.md`)
- **Date** : 2026-11-27
- **Lot** : 4 (CDC §6.2, critères 1 à 8 ; §4.3 mécanisme 5 ; §4.4 ; §4.5 ; §7.1 S8, S9, S14 ; annexe C.3)

## Question

L'agent est un service `SYSTEM` de la **session 0**, isolée depuis Windows Vista : elle n'a ni écran ni
accès à la station de fenêtres de l'utilisateur. Où capturer, encoder et injecter, de façon à couvrir
le cas limite du critère 3 — **l'invite UAC et le bureau de connexion** — sans affaiblir le
cloisonnement ? Avec quelles briques (CDC §4.5 : `windows-capture`, `xcap`, ou DXGI via `windows`) ?

## Contraintes qui décident

1. Le bureau sécurisé (`winsta0\Winlogon` : invite UAC, verrouillage, connexion) n'est lisible et
   pilotable que par `SYSTEM`. Un processus au jeton de l'utilisateur, même administrateur, ne peut ni
   le capturer ni y injecter (UIPI, ACL du bureau).
2. Au bureau de connexion, **personne n'est connecté** : `WTSQueryUserToken` échoue, il n'y a pas de
   jeton d'utilisateur à emprunter.
3. Rust pur dans `agent-windows` (vérification MSVC sans compilateur C en CI) ; aucun code copié de
   RustDesk ou MeshCentral (§4.2).
4. Un seul encodage par session quel que soit le nombre de spectateurs (mécanisme 5).

## Options étudiées

| Option | Verdict |
|---|---|
| Capturer depuis le service (session 0) | Impossible : la session 0 ne voit pas l'écran de la console. |
| Processus au **jeton de l'utilisateur** (`WTSQueryUserToken`, comme l'exécution « utilisateur connecté » du lot 2) | Écarté : échoue sans utilisateur (contrainte 2), ne peut pas ouvrir `Winlogon` ni piloter une fenêtre élevée (contrainte 1). |
| Agent utilisateur permanent lancé à l'ouverture de session | Écarté : un processus de plus à sécuriser en permanence, absent au bureau de connexion. |
| **Processus assistant `SYSTEM` dans la session de la console** (retenu) | Lancé à la demande par le service avec **son propre jeton `SYSTEM`** dont seule la session est changée ; suit le bureau d'entrée. Couvre l'UAC et la connexion. |
| Capture `windows-capture` (Windows.Graphics.Capture) | Écarté : WGC ne capture pas le bureau sécurisé et dépend du compositeur de la session de l'utilisateur ; le critère 3 serait manqué. |
| Capture `xcap` | Écarté : la capture vidéo continue est marquée « WIP » par le projet (CDC §4.5, §15 point 11) ; sous Windows elle repose sur les mêmes API (WGC/GDI) sans gestion du bureau sécurisé. Aucun test de compilation n'était utile pour trancher : les deux limites sont fonctionnelles, pas de compilation. |
| **DXGI Desktop Duplication** via le crate `windows` (retenu, écran choisi) | Fournie par le pilote, faible coût CPU, signale l'absence de changement ; la documentation Microsoft indique que seul un processus `LOCAL_SYSTEM` peut dupliquer le bureau sécurisé — c'est notre cas. Recréée à chaque bascule (`DXGI_ERROR_ACCESS_LOST`). |
| **GDI `BitBlt`** (retenu, « tous les écrans » et repli) | Fonctionne partout pour `SYSTEM` (pilote d'affichage de base, VM sans accélération, bascule en cours). |
| Encodage par une bibliothèque C (x264, libvpx, FFmpeg) | Exclu (contrainte 3). |
| **H.264 par Media Foundation** (retenu) | En Rust pur au-dessus de `windows` : encodeur matériel (transformée asynchrone) puis logiciel Microsoft (synchrone). Décodage navigateur par WebCodecs. |
| Repli **tuiles JPEG** (retenu) | Encodeur JPEG en Rust pur (`jpeg-encoder`), seules les tuiles de 64×64 modifiées : pour Windows N sans Media Feature Pack et Server Core. L'encodeur qui tourne est annoncé au technicien. |

**RustDesk n'a pas été étudié pour ce lot** (pas de lecture de son code) : rien n'en est repris, il n'y a
donc pas de note dans `docs/reference/`.

## Décision

### Processus

1. Le service reçoit `OpenChannel` (bureau). Il prend la session de la console
   (`WTSGetActiveConsoleSessionId` ; aucune → `no_interactive_session`).
2. **Consentement** (S9, critère 7) selon le mode du groupe, par `WTSSendMessageW` dans cette session :
   `ask` → Oui/Non, 20 s (sous les 30 s de raccordement de l'agent au relais), refus → `consent_denied`, silence → `consent_timeout` ; `notify` → message
   sans attente ; `none` → rien. Le texte dit ce que le technicien obtient : l'écran, le clavier et la
   souris, et le texte copié (presse-papiers, voir les décisions du commanditaire ci-dessous). Sans
   utilisateur connecté (écran de connexion), personne à qui demander : la session s'ouvre (le serveur
   a journalisé le mode et le technicien). Présence **inconnue** (`WTSQuerySessionInformationW` en
   échec ou tampon nul) : traitée comme un utilisateur connecté, on demande ; un dialogue qui ne peut
   pas s'afficher vaut refus.
3. Deux tubes nommés à sens unique (`\\.\pipe\rmm-desktop-<session>-c` et `-i`), DACL `D:P(A;;GA;;;SY)`,
   `PIPE_REJECT_REMOTE_CLIENTS`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, un seul exemplaire chacun. Deux tubes
   parce qu'un tube duplex en E/S synchrones sérialise lecture et écriture sur le même objet fichier.
4. Jeton : `OpenProcessToken` (service) → `DuplicateTokenEx` (primaire) →
   `SetTokenInformation(TokenSessionId, console)`. Lancement de `rmm-agent.exe desktop-helper --pipe …`
   par `CreateProcessAsUserW` sur `winsta0\default`, suspendu, dans un **objet de travail**
   (`KILL_ON_JOB_CLOSE`), puis relancé. Le service vérifie que le client de chaque tube est bien ce
   processus (`GetNamedPipeClientProcessId`) ; un chien de garde débloque l'attente s'il meurt ou tarde.
5. L'assistant : capture et encodage sur un fil rattaché au **bureau d'entrée** (`OpenInputDesktop`,
   `SetThreadDesktop`, nom par `GetUserObjectInformationW`) ; bascule vers `Winlogon` signalée
   (`desktop_changed`) et suivie d'une image clé ; injection (`SendInput`, codes de balayage) sur un fil
   rattaché lui aussi au bureau d'entrée ; presse-papiers texte dans les deux sens.
6. Ctrl+Alt+Suppr : `SendSAS` **depuis le service** (session 0), seul autorisé à l'émettre ; il exige
   la stratégie `SoftwareSASGeneration` à « Services » (1) ou « Services et applications d'accès
   facile » (3).
7. **Consentement redemandé en cours de session** (correctif de la revue de sécurité du
   2026-11-27) : une session ouverte à l'écran de connexion (personne à qui demander) ne doit pas
   laisser le technicien piloter, sans demande ni annonce, le bureau d'un utilisateur qui ouvre
   ensuite sa session. Le service observe la console toutes les 250 ms (`WTSGetActiveConsoleSessionId`,
   `WTSQuerySessionInformationW`) ; la décision est une fonction pure testée sous Linux
   (`consent::watch`) :
   - personne → utilisateur connecté (ou présence inconnue), en mode `ask` ou `notify` : images et
     entrées **suspendues** (rien ne part vers le relais, aucune entrée n'est injectée, tout est
     relâché), consentement appliqué pour ce nouvel utilisateur, annoncé au technicien par le
     contrôle `consent` (`asking`, puis `granted` ou `notified`) ; refus ou silence : la session se
     ferme (trame `Close` avec la raison pour le technicien, puis `ChannelRefused`
     `consent_denied`/`consent_timeout`, audité `channel.refused` par le serveur) ;
   - la console passe à une **autre session Windows** : l'assistant, rattaché à l'ancienne par son
     jeton, ne peut pas la suivre ; plutôt que de redemander un consentement pour une session qu'il ne
     pourrait pas servir, le bureau se ferme (`no_interactive_session`), quel que soit le mode. Le
     technicien le rouvre, avec le consentement de l'utilisateur de la nouvelle session ;
   - console absente un instant (`WTSGetActiveConsoleSessionId` = `0xFFFFFFFF`, bascule en cours) :
     rien ne change ; déconnexion : la référence redevient « personne », la connexion suivante est
     de nouveau consultée.

   Interrogation plutôt que notification : `SERVICE_CONTROL_SESSIONCHANGE` arrive au gestionnaire
   de contrôle du service, loin des sessions de bureau (il faudrait la leur diffuser), et la
   session 0 n'a pas de fenêtre pour `WTSRegisterSessionNotification` ; deux appels WTS par pas et
   par bureau ouvert ne coûtent rien. Au plus un pas (250 ms) s'écoule entre l'ouverture de session
   et la suspension.

   Audit : l'acceptation (`granted`) ou l'annonce (`notified`) d'un consentement redemandé est
   journalisée `desktop.consent` par le relais, qui lit le contrôle `consent` venu de la jambe agent
   (acteur : l'agent, qui rapporte la décision de l'utilisateur du poste ; détails : session,
   machine, état) ; le refus et le silence le sont par `channel.refused`. La console affiche l'état
   du consentement dans la visionneuse.

   Volume borné (#113) : le relais garde par session le dernier état rapporté par l'agent et ne
   journalise qu'une **transition** vers `granted` ou `notified` ; une répétition du même état
   n'écrit rien. Ces entrées passent par un seau par session (rafale de 30, puis une par 10 s,
   comme le seau d'audit de la passerelle, #4). Au-delà, la session est fermée (motif « trop de
   consentements de l'agent ») et le contrôle n'est pas diffusé : le technicien ne voit jamais un
   consentement sans trace d'audit. Constantes du code, sans réglage d'exploitation.

### Décisions du commanditaire du 2026-11-27

- **Presse-papiers « automatique, annoncé ».** Le presse-papiers texte reste relayé automatiquement
  dans les deux sens pendant une prise en main ; le dialogue (`ask`) et la notification (`notify`)
  le disent explicitement (« … pourra voir votre écran, utiliser votre clavier et votre souris, et
  le texte que vous copiez sera partagé avec lui »). En mode `none`, aucune interface n'est affichée
  sur le poste : le relais du presse-papiers n'y est pas annoncé, c'est le choix de l'administrateur
  du groupe, journalisé à l'ouverture.
- **Consentement « pour la session ».** Le consentement vaut pour la session de bureau : un second
  technicien qui rejoint une session ouverte n'est **pas** redemandé à l'utilisateur (comportement
  conservé) ; chaque arrivée de spectateur est auditée par le serveur. Le consentement n'est
  redemandé que lorsqu'un utilisateur arrive sur la console (point 7).

### Droits, et pourquoi le cloisonnement tient

- Aucun droit n'est ajouté : l'assistant porte **le jeton du service**, seule la session change
  (`SeTcbPrivilege`, que seul `SYSTEM` détient). Aucun jeton d'utilisateur n'est emprunté.
- C'est le binaire installé de l'agent (`current_exe`, `C:\Program Files\rmm`, ACL d'administration),
  sans moteur de script (N9), dans un objet de travail qui le tue avec la session.
- Il ne parle qu'au service, par des tubes que seul `SYSTEM` peut ouvrir, au nom aléatoire, sans
  client distant, créés en premier exemplaire (pas de squat), client vérifié par son identifiant.
- Un utilisateur de la session ne peut ni ouvrir ces tubes, ni ouvrir le processus `SYSTEM`, ni
  injecter dans le bureau sécurisé. Le serveur, lui, n'accepte la jambe spectateur qu'après la chaîne
  de l'API (jeton, organisation, liste d'IP S14, capacité `RemoteControl`), et le relais refuse tout
  message de contrôle émis par la mauvaise jambe ; l'agent le revérifie avant l'injection.

### Encodage et transport

- H.264 profil de base (aucune image B, décodable par tous les navigateurs), mode faible latence,
  débit constant ajustable à chaud, images clés **à la demande** (`CODECAPI_AVEncVideoForceKeyFrame`,
  demandées par le relais à l'arrivée de chaque spectateur) et très espacées sinon ; entrée NV12
  convertie en Rust (BT.601, plage limitée).
- Débit adaptatif : plafond choisi par le technicien (`quality`), baisse de 30 % dès qu'une image ne
  peut pas partir (file vers le relais pleine), remontée de 10 % toutes les 2 s sans encombrement.
- Trames : en-tête binaire versionné de 24 octets (écran, horodatage, image clé, codec, dernière
  entrée appliquée) + charge utile ; contrôles en JSON (`rmm_protocol::desktop`).
- Multiplexage : une chaîne d'encodage par session ; le relais diffuse, sert chaque spectateur à partir
  d'une image clé, et un second technicien qui ouvre le bureau de la machine **rejoint** la session.

## Vérification

- Compilation pour `x86_64-pc-windows-msvc` et `aarch64-pc-windows-msvc` (clippy `-D warnings`, étapes
  « Check Windows » de la CI) ; binaire construit par `build/agent-windows/Dockerfile`.
- Sous Linux : tubes, touches, géométrie, pixels (NV12), débit, consentement, chaîne de capture avec
  doublures (image clé, choix d'écran, bascule de bureau, encodeur en panne, file pleine, mesures),
  tuiles JPEG ; relais et API (`crates/server-relay`, `crates/server-api/tests/desktop.rs`,
  `crates/server/tests/terminal_e2e.rs` avec une plateforme de bureau synthétique) ; console
  (`apps/console/tests/unit/desktop-*.spec.ts`).
- **Non vérifié à ce jour** : le comportement réel sur Windows (UAC, connexion, encodeurs matériels,
  multi-écrans, latence, charge). Procédure : `docs/recette/lot4-bureau-distant.md`.

## Conséquences et limites connues

- Changement rapide d'utilisateur (la console passe à une autre session) : la session de bureau en
  cours se termine (`no_interactive_session`, point 7) ; le technicien la rouvre (nouvel assistant
  dans la nouvelle session, consentement de son utilisateur).
- Le curseur n'est pas incrusté dans l'image : la console affiche celui du technicien.
- Écran pivoté : la duplication DXGI rend l'image non pivotée (repli GDI à prévoir si constaté).
- Encodeur matériel exigeant des surfaces Direct3D (gestionnaire DXGI) : il échoue à la
  configuration et la chaîne passe à l'encodeur logiciel, annoncé au technicien.
- Ctrl+Alt+Suppr dépend de la stratégie `SoftwareSASGeneration` (à documenter dans le déploiement).
