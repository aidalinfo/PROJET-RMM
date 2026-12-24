# ADR 0021 — Icône de la barre des menus macOS : sessions des techniciens visibles, et fin à la demande de l'utilisateur

- **Statut** : accepté (vérifié en CI pour la logique et pour l'analyse clippy des cibles Apple ;
  **recette réelle sur un Mac à jouer**, voir « Ce qui reste à prouver »)
- **Date** : 2026-11-30
- **Demande** : « avec l'agent qui tourne, une petite icône en haut dans macOS, et pouvoir voir quand
  un technicien est connecté en bash à notre machine ». Choix du commanditaire : icône **toujours
  présente** ; sessions signalées : **terminal, bureau et transfert de fichiers** ; bouton pour
  **mettre fin** à une session.
- **Liens** : ADR 0019 (assistant dans la session de l'utilisateur, frameworks chargés à
  l'exécution), ADR 0008 (transferts), CDC §7.1 S9 (consentement).

## Question

Comment montrer en permanence à l'utilisateur d'un Mac qu'un technicien a ouvert une session sur
son poste (terminal en root, prise en main du bureau, transfert de fichiers), avec son nom et
depuis quand, et lui permettre d'y mettre fin, alors que l'agent est un démon root du domaine
`system` de launchd qui ne peut rien afficher, **sans changer la chaîne de construction** (pas de
SDK Apple, aucun framework lié : `finalize.sh`) ?

## Ce n'est pas un non-objectif

N5 (« pas d'application de bureau pour le technicien ») vise l'outil **du technicien**, qui reste la
console web. Ici, c'est de la **transparence pour l'utilisateur du poste assisté**, dans le
prolongement du consentement (S9) : rien n'est ajouté côté technicien.

## Contraintes qui décident

1. Le démon ne voit pas la session graphique (ADR 0019, contrainte 1) : l'icône doit vivre dans un
   processus de la session Aqua de l'utilisateur.
2. Aucun framework lié : AppKit est chargé à l'exécution, comme pour le presse-papiers du bureau
   distant (ADR 0019).
3. Un menu cliquable exige une **cible Objective-C** : un objet dont une méthode reçoit l'action.
   L'ADR 0019 avait évité toute déclaration de classe ; ici elle est inévitable.
4. Le terminal et le transfert ne transmettaient pas le nom du technicien à l'agent (seul le bureau
   le faisait, pour le consentement).

## Options étudiées

### Où vit l'icône

| Option | Verdict |
|---|---|
| **LaunchAgent** par utilisateur (`/Library/LaunchAgents`, `RunAtLoad`), relié au démon par une socket Unix (pair authentifié par `getpeereid`) | Écarté : un plist de plus à installer, mettre à jour et désinstaller, une socket nommée hors du répertoire 0700 de l'agent, et l'authentification du pair à écrire. Gardé en repli si la recette montre qu'un processus lancé par `launchctl asuser` ne tient pas sa place dans la barre des menus. |
| **Assistant résident lancé par le démon** (retenu) : `launchctl asuser <uid> sudo -n -H -u <nom> -- rmm-agent menubar-helper`, la ligne déjà recettée des commandes `LoggedOnUser` et du bureau distant | Rien à installer ; tubes anonymes créés par le démon (personne d'autre ne les tient) ; l'assistant a exactement les droits de l'utilisateur et meurt avec la fermeture de son entrée. Le démon relit l'utilisateur de la console toutes les 5 s : changement (déconnexion, changement rapide d'utilisateur) → l'ancien assistant est arrêté, un nouveau est lancé. |

### Ce que voit l'icône

Un **registre des sessions** dans le cœur portable de l'agent (`crates/agent/src/activity.rs`) :
le répartiteur y inscrit chaque canal du relais (terminal, bureau) et chaque transfert à son
ouverture, et l'en retire à sa fin, quelle qu'elle soit (garde). Chaque changement publie la liste
(canal `watch`). C'est le seul endroit qui connaît début **et** fin de toutes les sessions ; il est
testé sous Linux.

Le nom du technicien arrive par deux **ajouts compatibles** au protocole : `operator_name` dans
`TerminalParams` et dans `FileTransfer` (`#[serde(default)]`, omis quand il est vide). Le serveur y
met l'adresse du technicien, comme il le faisait déjà pour le bureau. Un agent plus ancien ignore le
champ ; un serveur plus ancien ne l'envoie pas et l'icône affiche « un technicien ».

Une session de bureau apparaît dès l'ordre reçu, donc **pendant** le dialogue de consentement
`ask` : c'est exact (un technicien demande à entrer), et elle disparaît aussitôt si l'utilisateur
refuse.

### Mettre fin à une session

| Option | Verdict |
|---|---|
| Menu en lecture seule | Écarté par le commanditaire. |
| **Ligne « Mettre fin à cette session »** par session (retenu) | L'assistant écrit `{"type":"end_session","session_id":…}` sur sa sortie ; le démon marque l'origine du canal (« utilisateur du poste ») **puis** annule son jeton, exactement comme un `CloseChannel` du serveur. Le motif remis au relais devient « fermée par l'utilisateur du poste » (« transfert interrompu par l'utilisateur du poste » pour un fichier) : le serveur l'enregistre tel quel dans l'audit (`fin côté agent : …`), **sans changement côté serveur**. Un transfert ainsi arrêté ne se reprend pas (ADR 0008, #288). |

Une demande ne peut viser qu'une session du registre (identifiant inconnu ou déjà fini : ignoré). Le
pouvoir donné est celui que l'utilisateur a déjà : couper ce qui se passe sur **son** poste. Les
tubes ne sont tenus que par le démon et l'assistant ; un autre processus de l'utilisateur ne peut
rien demander.

### Interface (AppKit chargé à l'exécution)

- Application **accessoire** (`setActivationPolicy:` 1) : ni Dock ni menu d'application.
- `NSStatusItem` à largeur variable ; image **SF Symbols** en mode modèle (`desktopcomputer` au
  repos, `person.wave.2.fill` quand une session est ouverte), titre de repli (`RMM`, `● RMM`) si le
  symbole manque ; bulle d'aide qui résume l'état.
- Menu reconstruit à chaque changement : « Assistance à distance », puis, sans session, le
  texte de la révision du 24/12/2026 ou, pour chaque session, « Terminal (ligne de commande) —
  alice@exemple.fr — depuis 14:32 » et « Mettre fin à cette session ».
- Classe **`RMMStatusController`** déclarée à l'exécution (`objc_allocateClassPair`,
  `class_addMethod`, `objc_registerClassPair`) avec deux méthodes `void (id, SEL, id)` :
  `rmmRefresh:` (redessiner) et `rmmEndSession:` (action des lignes ; la session est l'objet
  représenté par la ligne). Le fil qui lit l'entrée standard demande le dessin au fil principal par
  `performSelectorOnMainThread:withObject:waitUntilDone:` : AppKit n'est touché que sur le fil
  principal.
- Textes en **français ou en anglais** selon la première langue préférée de l'utilisateur
  (`+[NSLocale preferredLanguages]`) ; heure locale par `localtime_r`.
- Aucune autorisation TCC n'est nécessaire pour une icône.

Tout le code `unsafe` reste dans `crates/agent-macos/src/desktop/ffi/` (`statusbar.rs`), chaque
bloc commenté (`#![deny(clippy::undocumented_unsafe_blocks)]`).

### Robustesse

- Un assistant qui s'arrête dans les 30 s (AppKit absent, binaire inaccessible au compte de
  l'utilisateur) est relancé après 5 s, puis 10, 20… jusqu'à 5 min ; un même échec n'est journalisé
  qu'une fois. Jamais bloquant pour le reste de l'agent.
- Une écriture d'état bloquée plus de 2 s (assistant qui ne lit plus) arrête l'assistant.
- Lignes bornées à 64 Kio dans les deux sens ; ligne illisible ignorée.
- Arrêt de l'agent, ou redémarrage sur une mise à jour : l'entrée de l'assistant est fermée, il
  s'arrête ; le démon suivant en relance un.

## Décision

1. Registre des sessions dans le cœur (`Activity`), alimenté par le répartiteur pour les canaux du
   relais et les transferts ; `CloseOrigin` dans `ChannelContext` pour dire qui a annulé.
2. `operator_name` ajouté à `TerminalParams` et `FileTransfer` (compatible), rempli par l'API.
3. macOS : assistant `rmm-agent menubar-helper` résident dans la session de l'utilisateur de la
   console, lancé et surveillé par le démon (`crates/agent/src/macos_menubar.rs`) ; protocole par
   lignes JSON et modèle du menu dans `rmm_agent_macos::menubar`, testés sous Linux.
4. « Mettre fin à cette session » ferme la session comme le ferait le serveur, avec le motif
   « fermée par l'utilisateur du poste », audité.

## Vérification

- **En CI (`seve test`)**, sous Linux : registre (publication, tri, retrait, fin par l'utilisateur
  et motif), répartiteur (terminal et transfert montrés avec leur technicien, fin par l'utilisateur,
  fin par le serveur avec son motif, place du canal libérée), protocole (ancien JSON sans
  `operator_name`, champ omis quand vide), modèle du menu (repos, plusieurs sessions, anglais, sans
  horloge, nom nettoyé, langue), lignes du protocole (aller-retour, ligne illisible, ligne trop
  longue), assistant (demande de fin écrite, identifiant illisible ignoré, état lu ligne à ligne,
  arrêt explicite sans AppKit), chargement (runtime absent nommé), heure locale, ligne de commande
  `menubar-helper`.
- **Dans la construction macOS** : clippy `-D warnings` pour x86_64 et arm64 (seul endroit où
  `macos_menubar.rs` et l'appel réel à AppKit sont analysés), aucun framework lié.
- **Non vérifié en CI** : tout appel réel à AppKit (aucun runner macOS).

## Ce qui reste à prouver (recette sur un Mac)

Procédure au § 10.3 de `docs/exploitation/agent-macos.md` : icône présente après l'ouverture de
session, au repos puis active (terminal, bureau, transfert), texte du menu, « Mettre fin » sur
chaque type et motif dans l'audit, changement d'utilisateur, arrêt et mise à jour de l'agent,
langue anglaise, barre des menus pleine (l'icône peut être masquée par macOS : réglage « Autoriser
dans la barre des menus »).

## Limites assumées et suites possibles

- Fenêtre de connexion (personne connecté) : pas d'icône (pas de session graphique).
- Changement rapide d'utilisateur : seule la session **au premier plan** a l'icône.
- Windows et Linux : le registre est commun, l'affichage reste à faire (zone de notification
  Windows, indicateur de bureau Linux).
- Pendant le dialogue de consentement `ask`, « Mettre fin » n'est pris en compte qu'une fois le
  dialogue fermé (le consentement n'observe pas l'annulation) ; l'utilisateur a « Refuser » sous
  les yeux.
- Une prise en main rejointe par un second technicien n'affiche que le nom de celui qui l'a ouverte.
- Pas d'interrupteur pour masquer l'icône : à ajouter (configuration de l'agent ou du groupe) si un
  client le demande.
- La console du technicien affiche la fin de session avec le motif ; un message plus explicite
  (« l'utilisateur a mis fin à la session ») est une suite possible côté console.

## Révision du 24/12/2026 : ce que dit l'icône quand le registre est vide (#289)

Le registre ne contient que les canaux du relais (terminal, bureau) et les transferts. Les scripts
et les opérations de fichiers passés par le canal de contrôle n'y sont pas inscrits, pas plus que
les autres ordres de ce canal (installations, mises à jour). L'icône affichait pourtant « Aucun
technicien connecté » et « Personne n'a accès à ce poste en ce moment ».

Sur les trois systèmes, sans session, elle dit désormais ce qu'elle mesure : « Aucune session de
technicien en cours » et « Autres actions à distance non affichées ici. » (`idle_title` et
`idle_detail`, `crates/desktop/src/tray/view.rs`). Le menu de repli de macOS n'affiche que le titre, vrai à lui
seul. C'est un écart voulu avec la maquette.

Signaler ces actions dans le registre reste possible : il faudrait une nouvelle sorte de session
(protocole entre le service et l'assistant) et décider si l'utilisateur peut arrêter un script
(décision de produit). Ni l'un ni l'autre n'est pris ici.

## Révision du 30/11/2026 : popover de la maquette « Barre système »

La maquette du commanditaire (`Barre systeme.dc.html`, tours 1 et 2) remplace le menu par un
**popover** (1b, « retenu macOS »). Même décision d'architecture (assistant résident, tubes,
registre des sessions), autre rendu. Repris :

- **1b, popover** (`NSPopover` construit en Auto Layout, `crates/agent-macos/src/desktop/ffi/popover.rs`) :
  en-tête (« Assistance à distance », version de l'agent, pastille « 2 actives »), une **carte par
  session** — prise en main : initiales, adresse du technicien, puces « Écran » et « Contrôle »,
  bouton « Terminer » rouge ; terminal et transfert : symbole, technicien, « Invisible à l'écran »
  —, **chrono en direct** (minuterie d'une seconde), « Tout terminer » à partir de deux sessions,
  pied avec le nom du poste, son adresse IPv4 principale et l'état de la connexion ;
- **1e, états de l'icône** : image modèle (s'adapte au mode clair ou sombre) suivie d'une pastille
  « ● n » **orange** (session sans écran) ou **rouge** (un technicien voit l'écran, prioritaire),
  icône **grisée** quand le canal de contrôle est coupé ;
- **2e, récapitulatif** : à la fin d'une prise en main ou d'un terminal (jamais d'un transfert), le
  popover s'ouvre seul (technicien, type, durée) et se ferme au bout de 10 s ou sur « OK ».

Le démon envoie en plus l'état de la connexion (`connected`, d'après les événements de l'agent)
et le poste (`device` : nom, adresse, version) ; ajouts compatibles (`#[serde(default)]`).

**Écartés**, parce que le produit ne les fait pas : « Session enregistrée » (enregistrement hors
v1, CDC R2), « Suspendre », « Masquer mon écran », « Message » (fonctions à concevoir : protocole,
console), « Demander de l'aide » (non-objectif N1, décision du commanditaire), demande de droits
administrateur (2d : notion absente), consentement dans le popover et « Voir seulement » (2a),
pastille flottante (2c), Windows (1c) et Linux (1d). Le titre d'une carte est l'adresse du
technicien : son nom affiché (« Thomas · Aidalinfo ») suppose que le serveur le transmette.

**Robustesse** : toutes les classes et méthodes du popover sont vérifiées au chargement
(`instancesRespondToSelector:` pour les méthodes d'instance) ; une absence laisse l'icône sur le
**menu** de la première version. Aucune méthode qui rend une structure de plus de seize octets
n'est appelée (`fittingSize`, seize octets, est rendue en registres sur les deux architectures).

**Réglage visuel** : compilation locale sur le Mac du commanditaire (exception à la règle « pas de
build local », accordée pour cette tâche) et image PNG du popover écrite à chaque rendu quand
`RMM_MENUBAR_SNAPSHOT=<fichier>` est défini dans l'environnement de l'assistant (aide au réglage,
sans effet sinon).
