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
