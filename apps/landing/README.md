# Landing du produit

Page d'accueil de PALMI, reprise de la maquette « landing-palmi » (2026-12-11) : une page statique, sans
scène 3D, sans build ni dépendance npm (paquet `@rmm/landing` du workspace). Elle remplace la landing 3D
de Pulse RMM (three.js, images fixes de la scène, captures animées), retirée avec cette version.

## Lancer

```bash
pnpm --filter @rmm/landing dev      # http://localhost:3000/ (PORT=4000 pour un autre port)
pnpm --filter @rmm/landing test     # liens, polices, écrans, politique de contenu, serveur
```

`serve.mjs` est un serveur statique en Node pur (`node:http`). Les tests (`tests/`, `node:test`) tournent
dans la CI (`.seve/workflows/checks.yml`).

## Déploiement

Servie sur `https://rmm.pulsemyit.fr` par le cluster ecoprod (namespace `rmm`, dépôt
`infra-k8s-aidalinfo-ecoprod`, `clusters/INFRA-k8s-aidalinfo-ecoprod/rmm/landing.yml`). L'image
`rg.fr-par.scw.cloud/aidalinfo-prod/rmm-landing:vX.Y.Z` (`build/landing/Dockerfile`) ne contient que les
fichiers publics et `serve.mjs` (compte 65532, port 8080, cache de 5 min). Elle est publiée par
`.seve/workflows/main.yml` **avec la release du produit** (`docs/exploitation/release.md`) ; Flux la
déploie. Une retouche de la landing part donc en production à la release suivante.

## Contenu

| Section | Contenu |
|---|---|
| Ouverture | « Vos infrastructures, en main. », appels à l'action, écran Parc en thème sombre avec trois pastilles. |
| En bref | Quatre preuves : rien à configurer chez le client, une organisation par client, toutes les fonctions, AGPL-3.0. |
| Mise en route | Schéma console ⇄ agent (connexion chiffrée ouverte par l'agent), trois points. |
| Fonctions | Quatre onglets (clavier : flèches) qui changent l'écran de la console, six cartes. |
| Prestataires et MSP | Organisations cloisonnées, extrait du journal d'audit. |
| Code ouvert | AGPL-3.0, agent compris ; ce que PALMI ne fait pas. |
| Hébergement | Auto-hébergement ou offre hébergée (proposée par Pulse myIT). |
| Appel final et pied | Documentation, code source, pages juridiques. |

## Fichiers

- `index.html` : page, styles et script de page (barre qui se fonce au défilement, menu mobile, onglets,
  inclinaison des cartes au pointeur, apparition au défilement). Les icônes et les deux logos PALMI sont des
  symboles SVG en tête du `<body>`.
- `ecrans/*.webp` : écrans de la console tirés de la maquette (SVG vectoriels rendus en 2400 × 1500, 600 Ko
  en tout), **données fictives**. Ce ne sont pas des captures de la vraie console : `tools/landing-captures`
  (qui produit des captures réelles) n'est plus branché sur la page et pourra les remplacer quand la console
  portera l'identité PALMI.
- `palmi-tuile.svg` : favicon de la page. `icone-petite.svg` reste celui des pages juridiques.
- `vendor/fonts/geist/` : Geist 400, 500, 600 et Geist Mono 400, 500, fichiers non modifiés du paquet npm
  `geist` 1.9.2 (licence SIL OFL 1.1, empreintes dans `integrity.json`, vérifiées par les tests), les mêmes
  que ceux de la console. Geist 400 et 500 sont préchargées.
- `juridique/` : pages juridiques (issues #142 à #146), en Geist elles aussi.
- `email/rmm-hub.png` : signe des courriels déjà envoyés par la console (#138).

## Choix

- **Aucune ressource tierce.** Le serveur pose une politique de contenu : `script-src 'self'` plus les
  empreintes des deux scripts en ligne (la classe `js` posée dans l'en-tête, le script de page), calculées à
  chaque réponse ; `font-src 'self'` ; `style-src 'self' 'unsafe-inline'` ; `img-src 'self' data: blob:` (le
  motif de l'ouverture est un SVG en `data:`). Plus les en-têtes `X-Frame-Options`, `Referrer-Policy`,
  `Cross-Origin-Opener-Policy`, `Permissions-Policy`.
- **Sans JavaScript**, tout le contenu reste visible : l'apparition au défilement ne masque les blocs que si
  la classe `js` est posée. En mouvement réduit, ni animation ni inclinaison.
- **Écrans en WebP** plutôt que les SVG de la maquette (740 Ko chacun, glyphes en tracés) : le fichier joint
  les embarquait compressés en base64 et les décompressait dans le navigateur ; servis en fichiers, ils se
  mettent en cache et l'écran d'ouverture se charge en priorité.

## Limites

- Liens `#docs`, `#code`, `#contact` : cibles (dépôt public, documentation, contact) à décider.
- Les pages juridiques nomment encore le service « Pulse RMM » : leur texte attend le nom arrêté.
- Version anglaise à faire.
