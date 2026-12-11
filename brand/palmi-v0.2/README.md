# PALMI v0.2 · « le mot cadré »

Proposition d'identité pour PALMI (Plateforme d'administration libre de maintenance des infrastructures),
version 0.2 du 10 décembre 2026. **Rien n'est appliqué à la console** : ce dossier ne modifie ni
`apps/`, ni `docs/identite`, ni le brandbook RMM de `docs/brandbook/`. Nom et domaines non vérifiés
juridiquement ; les supports utilisent `palmi.example` et `console.palmi.example`.

## Lire

Ouvrir [`brandbook-palmi.html`](brandbook-palmi.html) dans un navigateur. Une seule page, lisible hors
ligne et au téléphone, en thème clair ou sombre, au même format que le brandbook RMM :

| Espace | Contenu |
|---|---|
| Socle de marque | Plateforme et publics, le mot cadré, voix, logo, typographie, icônes, couleurs, langage graphique, écran de connexion |
| Interface de la console | Principes, jetons, composants, gabarits, navigation, terminal, tableaux, retours, statuts, écrans de référence, mouvement, accessibilité, règles d'ajout |
| Applications & assets | Favicon, site et réseaux, imprimés, présentation avec Pulse myIT, courriels, côté appareil |
| Ressources | Téléchargement des logos SVG, des jetons, des contrastes et des règles d'ajout |

Chaque règle porte une étiquette : `existant` (relevé dans le dépôt, commit 6038ae8) ou `proposition`.

## Fichiers

| Dossier | Contenu |
|---|---|
| `logos/svg/` | Les 28 logos du kit, en tracés : logo, logo avec signature, symbole, petit symbole, mot, tuiles ; couleur, inversé, aubergine, blanc, noir. |
| `favicons/favicon.svg` | Favicon (petite tuile aubergine). |
| `design-tokens/` | `palmi.tokens.json`, `palmi.css` (thème sombre par `.dark` ou `data-theme="sombre"`), `contrastes.md` (70 paires), `palmi-console-correspondance.css` (essai sur branche, importé nulle part). |
| `brandbook/source/` | Ce qu'il faut pour reconstruire la page. |

La page utilise les SVG du kit tels quels. Les figures, les 12 maquettes de la console et les visuels de
communication sont les PDF du kit convertis en SVG, embarqués compressés.

## Reconstruire

Depuis `brand/palmi-v0.2/brandbook/source/`, avec `pdftocairo` (poppler) et le kit
`PALMI_BrandKit_v0.2` décompressé (ses PDF ne sont pas dans le dépôt) :

```sh
python3 -I preparer_svgz.py <dossier du kit>                # PDF du kit → svgz.json
python3 -I assembler_palmi.py template-squelette.html       # pages.html + squelette → template.html
python3 -I build_brandbook.py brandbook.config.json         # → ../../brandbook-palmi.html et ../../assets/
```

`build_brandbook.py` doit se terminer sans « Jetons non remplacés » ni « Icônes absentes ».
`svgz.json`, `template.html` et `assets/` sont produits par le build et ne sont pas suivis.

## Décisions à valider

1. Adopter le mot cadré v0.2 et la palette aubergine, viseur, lavande.
2. Recherche d'antériorité sur le nom et les domaines.
3. Titulaire de la marque et politique d'usage.
4. Tester le logo et les favicons auprès d'administrateurs.
5. Valider les couleurs imprimées sur épreuve.
6. Décider d'un essai des jetons sur une branche dédiée de la console.

Un projet porté par Pulse myIT.
