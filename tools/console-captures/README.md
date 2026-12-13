# Captures avant/après de la console

Captures de recette de la refonte PALMI (`docs/console/palmi/`) : la **vraie console**, construite et servie
sur une base amorcée (`db:seed`), avec des **données fictives** à la place de l'API Rust. Aucun serveur Rust,
aucun agent, aucune pile locale.

| Fichier | Rôle |
|---|---|
| `capture.mjs` | Playwright : écrans à 1 280 et 390 px, clair et sombre, en JPEG ; `rapport.txt` (appels sans donnée fictive, erreurs de la page, défilement horizontal, commandes sous 44 px ou rognées à 390 et 800 px) |
| `run.sh` | de bout en bout dans un job à service `postgres` : base amorcée une fois, puis « après » (arbre du job) et « avant » (base de la tâche, worktree à part avec ses dépendances) |

Les données fictives sont celles de la landing (`tools/landing-captures/fixtures.mjs`, Cabinet Morel),
réutilisées sans les modifier, complétées dans `capture.mjs` par ce que la landing ne montre pas : un poste
désactivé, des correctifs Windows en attente, des fenêtres de maintenance, une tâche planifiée, un paquet.
Le bureau distant affiche un bureau fictif dessiné par `capture.mjs`.

## Refaire les captures

Pendant une tâche (le dispatch ne vise que `main`), ajouter temporairement le workflow à
`.seve/workflows/tache.yml` (`console-captures: { uses: ./.seve/workflows/console-captures.yml }`), lancer
`seve test`, rapatrier l'artefact, puis retirer la ligne avant le land :

```bash
seve ci runs --limit 3                                         # repérer le run de `seve test` (r_…)
seve ci download <run> -n console-captures -D /tmp/captures
```

Sur `main` : `seve ci dispatch console-captures.yml`. `CAPTURES_AVANT=<commit>` change la version
« avant » (par défaut, le dernier commit qui n'est pas un snapshot Sève) ; `CAPTURES_ONLY=connexion,bureau`
restreint les écrans.

## Réglages

- Compte `admin@rmm.test` (propriétaire de `cabinet-morel` dans `db:seed`), `fr-FR`, Europe/Paris.
- Thème forcé par `prefers-color-scheme` et la clé `rmm-color-mode` de la console.
- `playwright-core` 1.64.0, installé hors du dépôt par `run.sh` : la version du Chromium déjà présent sur
  les runners (révision 1248). Aucune dépendance ajoutée au workspace.
