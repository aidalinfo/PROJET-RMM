# Captures de la console pour la landing

Les huit écrans de la section « Fonctions » de la landing (`apps/landing/captures/`) sont des captures de
la **vraie console**, avec des **données fictives** : aucun serveur Rust, aucun agent, aucune donnée réelle.

| Fichier | Rôle |
|---|---|
| `fixtures.mjs` | le parc fictif (Cabinet Morel, onze postes) servi à la place de l'API `/api/v1`, les huit écrans (adresse, clics de préparation, zones animées) |
| `capture.mjs` | Playwright : connexion avec un compte de `db:seed`, API, relais (terminal, bureau) et flux SSE simulés, captures WebP 2048 × 1280, `captures.js` |
| `run.sh` | de bout en bout dans un job à service `postgres` : base amorcée, console construite et servie, captures |

Ce qui est simulé : les réponses de l'API (formes de `packages/api-client/openapi.json`), le flux SSE
d'une exécution, et les jambes spectateur du relais : le terminal reçoit une sortie VT, le bureau une image
JPEG (le bureau fictif dessiné par `Ecrans.remoteDesktop` d'`apps/landing/ecrans.js`). Un appel sans
donnée est journalisé (« sans fixture ») et répond 404.

## Refaire les captures

Quand l'interface de la console change :

```bash
seve ci dispatch landing-captures.yml
seve ci runs --workflow landing-captures.yml --limit 1           # repérer le run (r_…)
seve ci download <run> -n landing-captures -D /tmp/captures
cp /tmp/captures/dist/captures/* apps/landing/captures/
```

Pendant une tâche (le dispatch ne vise que `main`), ajouter temporairement le workflow à
`.seve/workflows/tache.yml` (`landing-captures: { uses: ./.seve/workflows/landing-captures.yml }`), lancer
`seve test`, rapatrier l'artefact du run, puis retirer la ligne avant le land.

`captures.js` donne, pour chaque écran, les zones que la landing anime par-dessus la capture (unités
1600 × 1000) : `desktop` (pointeur sur le bureau distant), `cursor` et `terminal` (frappe d'une commande),
`focus` (halo). Un sélecteur `row:<texte>` vise la ligne qui contient ce texte.

## Réglages

- Fenêtre 1600 × 1000 en double densité, thème clair, `fr-FR`, compte `tech@rmm.test` (technicien) dans
  l'organisation `cabinet-morel` de `db:seed`.
- `playwright-core` 1.64.0, installé hors du dépôt par `run.sh` : c'est la version du Chromium déjà
  présent sur les runners (révision 1248). Aucune dépendance ajoutée au workspace.
