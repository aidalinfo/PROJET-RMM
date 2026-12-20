# Console : refonte à la marque PALMI

Spec : issue GitHub « Console : refonte UI/UX à la marque PALMI ». Brandbook : `brand/palmi-v0.2/`.

## Captures « avant » (`captures-avant/`)

Prises le 11/12/2026 sur l'aperçu Sève de `main` (`925b490`), compte de développement `admin@rmm.test`,
Chromium sans interface, langue française. Nom : `<écran>-<largeur>-<thème>.jpg` (1 280 px bureau, 390 px
téléphone, clair ou sombre).

| Écran | Route |
|---|---|
| connexion, mdp-oublie | `/login`, `/forgot-password` |
| tiroir | `/devices` à 390 px, menu ouvert |
| appareils, enrolement | `/devices`, `/devices/enrollment` |
| executions, execution-nouvelle | `/executions`, `/executions/new` |
| deploiements, actions-ia | `/deployments`, `/ai-actions` |
| aide, aide-article | `/help`, `/help/getting-started` |
| reglages, reglages-politiques, reglages-securite, organisation | `/settings`, `/settings/policies`, `/settings/security` (après seulement), `/settings/organization` |
| utilisateurs | `/users` |
| courriel-invitation | gabarit compilé `invitation`, valeurs fictives |

Limite : l'aperçu n'a pas l'API Rust. Les listes et les réglages qui en dépendent s'affichent en état
d'erreur ; la fiche d'appareil, le terminal et le bureau à distance ne sont pas capturés ici. Ils le seront sur
une pile complète au lot 3. Pour la même raison, l'absence de défilement horizontal mesurée à 390 px
(`scrollWidth − innerWidth` = 0 sur chaque écran) ne vaut pas pour des listes remplies.

## Captures « après » du lot 1 (`captures-apres-lot1/`)

Mêmes écrans, mêmes conditions, sur l'aperçu de la tâche du lot 1 (jetons et polices PALMI). Seules les
couleurs, la graisse 700 et la largeur de la barre latérale (240 px) changent ; le logo, le nom, le panneau
de connexion et les courriels changent aux lots 2, 3 et 5. Le carré du logo, en viseur sur l'aubergine de la
barre latérale, est une paire interdite par le brandbook : il disparaît au lot 2 avec le logo PALMI.

## Captures « après » du lot 2 (`captures-apres-lot2/`)

Lot 2, marque (#123, #127) : logo PALMI du kit, favicon, nom « PALMI », titre d'onglet. Prises le 12/12/2026
sur l'aperçu Sève de la tâche du lot 2, mêmes conditions que ci-dessus. Les « avant » sont celles de
`captures-apres-lot1/` (barre latérale avec le carré « hub » en viseur sur l'aubergine, nom « RMM »).

| Capture | Route | Avant | Ce qui change |
|---|---|---|---|
| appareils | `/devices` (bureau) | `captures-apres-lot1/appareils-1280-*` | barre latérale : logo inversé du kit (32 px de haut, zone de protection de 10 px), plus de carré « hub » ni de ligne « Administration du parc » |
| tiroir | `/devices` à 390 px, menu ouvert | `captures-apres-lot1/tiroir-390-*` | même logo dans le tiroir |
| connexion | `/login` | `captures-apres-lot1/connexion-*` | logo couleur en clair, inversé en sombre ; le panneau de droite ne change qu'au lot 3 |
| page-d | `/d/<identifiant>` | aucune (écran non capturé avant) | logo couleur ou inversé ; sans API Rust, la page s'affiche en état d'erreur |
| erreur | `/cette-page-n-existe-pas`, connecté | aucune | page 404 dans la coque, titre d'onglet « Page introuvable · PALMI » |
| onglet-icones | planche | `favicon.svg` RMM (carré « hub » bleu) | `favicon.svg` du kit, `favicon.ico` (16, 32, 48) et `apple-touch-icon.png` (180, carré plein), servis par la console |

Déconnecté, une adresse inconnue renvoie à la connexion (garde de navigation) : la page d'erreur n'y prend le
gabarit de connexion que si la coque ne peut pas se charger, cas non reproduit ici.

Titres d'onglet relevés (`document.title`), identiques en clair et en sombre, à 1 280 et 390 px :

| Route | Titre |
|---|---|
| `/login` | Connexion · PALMI |
| `/d/<identifiant>` | Télécharger l’application · PALMI |
| `/devices` | Appareils · PALMI |
| `/cette-page-n-existe-pas` (connecté) | Page introuvable · PALMI |

## Captures avant/après du lot 3 (`captures-avant-lot3/`, `captures-apres-lot3/`)

Lot 3, écrans (#129, #131, #157) : prises le 13/12/2026 sur les runners Sève par
`tools/console-captures/` (workflow `console-captures.yml`). La vraie console est construite et servie sur
une base amorcée, compte `admin@rmm.test`. L'API Rust est remplacée par des données fictives (parc « Cabinet
Morel » de la landing, avec un poste désactivé, des correctifs, des fenêtres de maintenance, une tâche
planifiée et un paquet). Le terminal et le bureau à distance passent par un relais simulé. Le « avant » est
`main` au lot 2 (`d1f6149b`), construit dans le même job. Les captures sont à 1 280 et 390 px, en clair et
en sombre. Aucun écran n'a de défilement horizontal à 390 px (`scrollWidth − innerWidth` = 0).

| Capture | Route | Ce qui change |
|---|---|---|
| connexion | `/login` | panneau aubergine statique à gauche au bureau : logo inversé, signature « Vos infrastructures, en main. », symbole PALMI en filigrane, hôte réel. Plus de scène 3D (`three` retiré de la console) ni de pastille d'état. Au téléphone, une seule colonne : logo, formulaire, pied. |
| appareils, appareil | `/devices`, `/devices/<id>` | pastilles d'état avec une icône (en ligne, hors ligne, désactivé) ; hors ligne en statut neutre |
| correctifs | `/devices/<id>/updates` | pastille « N correctifs en attente » |
| terminal, bureau | `/devices/<id>/terminal`, `/devices/<id>/desktop` | boutons des barres à 44 px sous 960 px, 36 px au-delà (30 px avant) |
| maintenance-menu, taches-planifiees-menu | `/maintenance-windows`, `/scheduled-tasks`, menu « ⋯ » ouvert | l'action danger nomme son objet (« Supprimer la fenêtre de maintenance ») |
| paquet-retrait | `/packages/<id>`, retrait d'une version | bouton de confirmation « Retirer la version » |
| organisation | `/settings/organization` | bouton « Supprimer l'organisation » |

Hors captures : l'interrupteur « Déconnecter les autres sessions » (Paramètres › Sécurité, modale du mot de
passe) a maintenant un nom accessible (testé dans `palmi-screen-controls.spec.ts`). Le terminal garde le
titre « {shell} · {nom} » (#131), déjà corrigé au lot 1.

## Captures avant/après du lot 4 (`captures-avant-lot4/`, `captures-apres-lot4/`)

Lot 4, version téléphone (#125) : prises le 13/12/2026 sur les runners Sève par `tools/console-captures/`,
dans les mêmes conditions que le lot 3. Le « avant » est `main` après les lots 3 et 5 (`3442ed1f`).

L'outil couvre maintenant toutes les listes. Données fictives ajoutées : exécutions, scripts, déploiements,
paquets, audit, jetons d'enrôlement, recherche de logiciel, enregistrements de terminal et versions d'agent. Il
capture aussi la carte d'ouverture du terminal et les menus « ⋯ » ouverts du terminal et du bureau (390 px).

Il relève, dans `rapport.txt`, à 390 px et à 800 px (tablette, mesure sans capture) :

- le défilement horizontal de la page (`scrollWidth − innerWidth`) ;
- chaque commande (bouton, lien-bouton, liste déroulante, case, interrupteur) de moins de 44 px au doigt, zone
  d'appui d'un `::before` comprise ;
- chaque commande rognée par la fenêtre ou par un parent qui masque son débordement, sans pouvoir défiler.

Un écran qui reçoit un 429 de Better Auth (100 requêtes par 10 s) est repris une fois, capture comprise.

| Relevé (390 et 800 px) | Avant | Après |
|---|---|---|
| Défilement horizontal de la page | Enrôlement : 130 px | aucun |
| Commandes rognées | barre du bureau à 390 px : clavier, plein écran, quitter, « ⋯ », « Terminer la session » ; « Ajouter un appareil » (Enrôlement) | aucune |
| Commandes de moins de 44 px | 115 relevés : voir le détail sous le tableau | aucune |

Détail des 115 relevés « avant » :

- boutons à 38 px partout ;
- cases de 18 px ;
- filtres d'état et vue liste/grille d'Appareils à 32 px ;
- pagination à 32 px ;
- « ⋯ » et actions de ligne à 32 px ;
- entrées du menu flottant à 32 px ;
- liste déroulante à 40 px.

Les menus « ⋯ » du terminal et du bureau n'ont pas de capture « avant » (`ÉCHEC` dans le rapport) : ils n'existent pas sur `main`.

| Capture | Route | Ce qui change |
|---|---|---|
| terminal, terminal-menu | `/devices/<id>/terminal` | Au téléphone, la barre passe de trois à deux lignes : d'abord le titre et le contexte, puis l'état, « ⋯ » (effacer, copier, inviter) et « Terminer la session ». |
| terminal-ouverture | idem, avant l'ouverture | Choix du shell à 44 px sous 960 px. |
| bureau, bureau-menu | `/devices/<id>/desktop` | Au téléphone, quatre actions passent dans « ⋯ » : presse-papiers, Ctrl+Alt+Suppr, plein écran et quitter. Restent visibles, sur deux lignes : la qualité, le clavier (icône seule) et « Terminer la session ». Plus rien n'est coupé. |
| enrolement | `/devices/enrollment` | « Ajouter un téléphone Android » passe bien dans « ⋯ » au téléphone : la classe `rmm-btn`, hors couche, l'emportait sur `hidden`. Plus de défilement horizontal. |
| appareils | `/devices` | Filtres d'état, vue liste/grille, filtre d'aide et actions de sélection à 44 px sous 960 px. |
| autres écrans | listes, réglages, détail | Sous 960 px, boutons (`rmm-btn`) et listes déroulantes d'au moins 44 px. Les cases à cocher et les petites croix (`rmm-touch`) gardent leur dessin, avec une zone d'appui de 44 px. « ⋯ », actions de ligne, puces de filtre, lecteur d'enregistrement et liens du tiroir de navigation passent à 44 px. |

Les listes étaient déjà en fiches sous 640 px (`list.css`, recettes du 8 et du 9/12) : le lot ne change pas
leur mise en page. Entre 640 et 959 px, elles restent en grille dans une carte qui défile horizontalement ; ce
rendu est mesuré, pas capturé. La connexion n'est pas reprise : elle ne change pas.

## Captures avant/après de #202 (`captures-avant-202/`, `captures-apres-202/`)

Quatre frictions ergonomiques relevées avant la communication du 21/12 (#202) : prises le 17/12/2026 sur les
runners Sève par `tools/console-captures/` (écrans `appareils`, `appareil`, `correctifs`, `audit`), dans les
mêmes conditions que le lot 3. Le « avant » est `main` à `d06912ac`. À 390 et 800 px, `rapport.txt` ne relève
ni défilement horizontal, ni commande rognée, ni commande de moins de 44 px.

| Capture | Route | Ce qui change |
|---|---|---|
| appareil, correctifs | `/devices/<id>`, `/devices/<id>/updates` | Onglets dans l'ordre d'usage (Général, Bureau, Terminal, Fichiers, Scripts, Logiciels, Correctifs, Journaux) : les huit tiennent à 1 280 px (« Correctifs » était coupé, les suivants invisibles). Quand ils ne tiennent pas (téléphone), fondu et chevron du côté caché, et l'onglet courant est amené dans la vue. |
| appareil, correctifs | idem | Fil d'Ariane « Cabinet Morel › Appareils › PC-COMPTA-02 » ; plus de lien « Retour ». Au téléphone, seul le nom reste, précédé d'un retour vers Appareils. |
| correctifs | `/devices/<id>/updates` | Classification et gravité traduites, en pastilles (« Mises à jour de sécurité », « Définitions », « Mises à jour » ; « Critique », « Important »), au lieu des valeurs Windows en anglais. Bouton « Installer (0) » grisé expliqué : « Cochez des correctifs à installer. », avec le raccourci « Tout cocher : sécurité ». |
| toutes | barre latérale | Pastille d'« Appareils » en couleur « attention » avec l'icône d'aide, infobulle « 11 demandes d'aide en attente » : elle ne se lit plus comme un nombre d'appareils. |
| audit | `/audit` | Nom de l'organisation en tête du fil d'Ariane sur toutes les rubriques d'une organisation (pas sur Serveur, Paramètres ni Aide). |
