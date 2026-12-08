# Brandbook RMM

La marque et les règles d'interface de la console (nom de code RMM), en une seule page HTML lisible hors
ligne : principes, voix et glossaire, symbole, couleurs, typographie, jetons, composants, gabarits,
accessibilité, règles d'ajout d'une fonctionnalité.

**Version 0.3.1 (brouillon, 8 décembre 2026).** Chaque règle porte une étiquette : `existant` (relevé dans
le code ou la maquette), `décidé` (validé par le commanditaire) ou `proposition` (à valider). Une
proposition ne devient une règle qu'après validation. La maquette (`maquette/`) reste la référence pour
l'interface ; le brandbook ne la remplace pas.

## Lire

Ouvrir [`brandbook-rmm.html`](brandbook-rmm.html) dans un navigateur : police, symbole et icônes sont
embarqués, rien n'est chargé depuis le réseau. La page fonctionne aussi au téléphone et en thème sombre.

| Fichier | Contenu |
|---|---|
| `brandbook-rmm.html` | Le brandbook (27 pages). |
| `assets/` | Fichiers téléchargeables depuis la page Ressources : jetons CSS et JSON, règles d'ajout d'une fonctionnalité, symbole, licence de la police. Écrits par le build. |
| `livrables/livrable-ecarts-rmm.html` | Où la console s'écarte du brandbook et de la maquette : 8 problèmes communs, 13 écrans ou zones, 4 lots de correction. Chaque écart a son issue, étiquette `ecart-brandbook`. |
| `livrables/runbook-rmm.html` | Les 5 règles communes, les 6 décisions UI du 8 décembre 2026 et la procédure pour comparer brandbook et console à chaque version. |
| `source/` | Ce qu'il faut pour reconstruire la page (ci-dessous). |

## Modifier et reconstruire

Le contenu des pages est dans `source/pages.html`. Le build lit le jeu d'icônes Material Symbols
installé avec les dépendances de la console (`apps/console/node_modules/@iconify-json/material-symbols`,
après `pnpm install`). Il ne lance pas la console. Depuis `docs/brandbook/source/` :

```sh
python3 -I assembler_gabarit.py template-squelette.html   # pages.html + squelette → template.html
python3 -I build_brandbook.py brandbook.config.json       # → ../brandbook-rmm.html et ../assets/
```

- `assembler_gabarit.py` : applique les couleurs, la police et les règles propres à RMM au squelette
  générique, et y insère `pages.html`.
- `build_brandbook.py` : embarque la police Geist (`*.woff2`, licence OFL dans `OFL-Geist.txt`), le
  symbole (`docs/identite/logo/`) et les icônes utilisées (`apps/console/node_modules/@iconify-json/material-symbols`).
  Il doit se terminer sans « Jetons non remplacés » ni « Icônes absentes ».
- `rmm-tokens.css` / `rmm-tokens.json` : les jetons de la console (`apps/console/app/assets/css/main.css`)
  tels que le brandbook les documente. À mettre à jour quand `main.css` change.

Après une modification, vérifier la page à 1 280 et 390 px, en clair et en sombre (procédure dans le
runbook). Les livrables sont des pages générées : les mettre à jour avec le brandbook.

## Limites connues

- La console n'a pas été vue à l'écran pendant la rédaction : les constats viennent du code (commit
  `23860b3`) et de la maquette. Ils sont à confirmer sur une instance de démo.
- Le nom du produit et le logotype ne sont pas arrêtés (CDC §5) : la console garde le carré « hub » et
  le nom de code RMM d'ici là.
- Trois défauts de la console sont reproduits volontairement dans les aperçus (bleu sur bleu doux,
  pied des courriels, bouton danger en thème sombre) : ils suivront les corrections de la console.

## Versions

| Version | Date | Ce qui change |
|---|---|---|
| 0.3.1 | 8 déc. 2026 | Arbitrages de design : gris d'indication sombre `--text-3` à #86898F (4,7:1 sur `--surface-2` ; la proposition #83868C n'avait que 4,53:1, marge trop juste d'un navigateur à l'autre), bouton-icône standard de 38 px au bureau et 44 px de zone tactile sous 960 px (`.rmm-icon-btn`). |
| 0.3 | 8 déc. 2026 | Une seule interface : le brandbook prend la coque et les jetons de la console (barre latérale graphite, titres à 28 px, texte de lecture à 16 px, tableaux en cartes, thème sombre). Seules les planches d'exemple gardent leur mise en scène. |
| 0.2 | 8 déc. 2026 | Racine de la console à 16 px décidée ; symbole présenté comme candidat. |
| 0.1 | 8 déc. 2026 | Première version, 27 pages, à partir du code et de la maquette. |
