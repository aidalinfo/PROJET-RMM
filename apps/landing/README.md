# Landing du produit

Page d'accueil de Pulse RMM, issue du prototype « relais-3d » (fusion des propositions Signal et
Parc), en scène 3D temps réel. Fichiers statiques, sans build ni dépendance npm (paquet `@rmm/landing`
du workspace).

## Lancer

```bash
pnpm --filter @rmm/landing dev      # http://localhost:3000/ (PORT=4000 pour un autre port)
pnpm --filter @rmm/landing test     # liens, importmap, nom, images de repli, serveur
```

`serve.mjs` est un serveur statique en Node pur (`node:http`). La page s'ouvre aussi directement en
`file://`. Les tests (`tests/`, `node:test`) tournent dans la CI (`.seve/workflows/checks.yml`).

## Déploiement

Servie sur `https://rmm.pulsemyit.fr` par le cluster ecoprod (namespace `rmm`, dépôt
`infra-k8s-aidalinfo-ecoprod`, `clusters/INFRA-k8s-aidalinfo-ecoprod/rmm/landing.yml`). L'image
`rg.fr-par.scw.cloud/aidalinfo-prod/rmm-landing:vX.Y.Z` (`build/landing/Dockerfile`) ne contient que les
fichiers publics et `serve.mjs` (compte 65532, port 8080, cache de 5 min). Elle est publiée par
`.seve/workflows/main.yml` **avec la release du produit** (même tag que rmm-server et rmm-console,
`docs/exploitation/release.md`) ; Flux la déploie. Une retouche de la landing part donc en production à
la release suivante.

## Écrans des fonctions

Les huit écrans de la section « Fonctions » sont des **captures de la vraie console** avec des données
fictives (`captures/*.webp`, 2048 × 1280, 650 Ko en tout), produites par `tools/landing-captures`
(workflow `landing-captures.yml`, mode d'emploi dans son README). `ecrans.js` les peint sur l'écran de la
scène et sur l'écran 2D du repli, puis anime par-dessus une petite zone relevée à la capture
(`captures/captures.js`) : le pointeur sur le bureau distant, la frappe d'une commande dans le terminal,
un halo sur l'élément clé des autres écrans. La capture du bureau est attendue au démarrage (2,5 s au
plus, comme les polices) ; les sept autres se chargent ensuite.

## Direction

L'énergie de Signal porte l'ouverture : le titre en Archivo condensé, le bleu `#156cdd`. Derrière,
la matière de Parc : le parc en maquette, de nuit.

L'ouverture montre le parc en plan large, de nuit, derrière le texte, avec un dégradé sombre côté
texte pour la lisibilité ; le symbole n'est que dans l'en-tête. Un pointeur de souris en volume
survole le parc, descend sur l'écran d'un poste de l'accueil et clique (onde sur l'écran, anneau sur
le plateau), puis sort par la droite ; la caméra part de là vers le chapitre suivant.

La scène reste fixe et les textes défilent par-dessus, en HTML, à gauche (en cartes en bas sur
téléphone) ; la caméra suit des repères posés dans les textes, avec un lissage. Un seul passage est
collant : l'écran des fonctions.

| Chapitre | Ce que fait la scène |
|---|---|
| Ouverture (120vh) | Le parc en plan large ; le pointeur clique sur l'écran d'un poste de l'accueil, la caméra part de là. |
| 01 Connexion (§7.6) | Une trajectoire continue en trois temps : vue rasante puis vue d'ensemble (trois organisations, 16 postes, un flux bleu sortant de chaque poste), les deux écouteurs du serveur (`agents.<domaine>`, `console.<domaine>`) avec la tentative rouge d'une IP hors liste, puis la session du technicien à travers le relais jusqu'à un poste de l'accueil. |
| 02 Fonctions | La caméra entre dans l'écran de ce poste et s'y arrête. Huit onglets (clavier : flèches, Début, Fin) ; au défilement, les huit fonctions se succèdent sur l'écran, chacune s'ouvrant en cercle depuis le pointeur. Un onglet cliqué fait défiler jusqu'à sa position. |
| 03 Multi-organisations (§7.5) | La caméra longe la cloison ; tentatives rouges arrêtées. Extrait `OrgScope`, quatre tests C3 (noms réels), interrupteurs par organisation, en un seul passage. |
| 04 Journal d'audit | Entrées avec les vrais noms d'actions ; chaque nouvelle entrée cercle de lumière le poste visé. |
| 05 Mise à jour des agents | Vague de témoins bleu, ambre, vert ; un poste en rouge revient à sa version. |

Viennent ensuite trois plans pleins, sans 3D : sécurité et plateformes (règles S du CDC, tableau des
systèmes), licence et exploitation (AGPL-3.0 en aplat bleu, arborescence réelle du dépôt, les deux
offres, ce que le produit ne fait pas), appel final.

## Longueur

Mesurée par `document.scrollHeight / innerHeight` (Chromium, 2026-12-02), la version précédente
faisait environ 31 hauteurs d'écran :

| Mode | 1440 × 900 | 390 × 844 |
|---|---|---|
| Scène 3D | 12,3 | 15,3 |
| Repli (images fixes, mouvement réduit) | 9,9 | 13,7 |

Sur téléphone, les textes passent en cartes pleine largeur et prennent plus de hauteur, d'où l'écart.

## Choix

- **three.js 0.170.0**, servi par la landing elle-même depuis `vendor/three/` (fichiers non modifiés du
  paquet npm, empreintes dans `vendor/three/integrity.json`, vérifiées par les tests ; module ES et
  `importmap` à chemins relatifs, aucun CDN) : `RoundedBoxGeometry`,
  `BufferGeometryUtils`, `EffectComposer`, `RenderPass`, `UnrealBloomPass`, `OutputPass`, `ShaderPass`.
  Aucun modèle 3D, aucune texture ni HDRI tiers : tout est construit dans `scene.js`.
- **Polices** servies par la landing elle-même depuis `vendor/fonts/` (plus de Google Fonts) : Archivo
  variable (titres, graisse et chasse), IBM Plex Sans 400, 500, 600 (texte) et IBM Plex Mono 400, 500
  (code), sous-ensemble latin, woff2 non modifiés des paquets npm Fontsource (licence SIL OFL 1.1,
  empreintes dans `vendor/fonts/*/integrity.json`). Les règles `@font-face` sont en tête du `<style>` de
  `index.html` ; Archivo et IBM Plex Sans 400 sont préchargées. Un caractère hors du sous-ensemble latin
  s'affiche dans la police de repli du système.
- **Modèles** : écrans avec dalle, menton, dos bombé, plaque VESA, charnière, bras et pied ; claviers
  à touches individuelles (environ 60 par clavier, en instances), souris, tapis ; bureaux à piètement
  en T, poutre, voile de fond, goulotte et passe-câble ; câbles courbes (tubes Catmull-Rom) de l'écran
  au sol ; chaises à cinq branches et roulettes, vérin, dossier galbé, accoudoirs ; tasses, carnets,
  pots à crayons, notes adhésives, lampes de bureau ; par organisation un rangement bas avec classeurs,
  une imprimante, une grande plante en feuilles. Cloisons en montants aluminium, soubassement en feutre
  et vitrage dépoli. Baies du serveur équipées (1U, 2U, commutateurs, obturateurs, onduleur, dessinés
  en atlas), plusieurs centaines de témoins qui clignotent, cordons de brassage, grille de toit, dalles perforées.
- **Matières procédurales** (canvas, bruit périodique calculé au chargement) : cartes de relief pour
  le grain du plastique, l'aluminium brossé, le tissu ; moquette de teinte propre à chaque
  organisation ; stratifié des plateaux ; sol laqué sombre. Verre des écrans avec un reflet qui glisse
  selon le point de vue.
- **Lumière** : environnement de studio construit dans la page (dégradé et quatre sources, filtré par
  `PMREMGenerator`) au lieu de `RoomEnvironment` ; ombres douces calculées une fois ; ombres de contact
  sous chaque objet ; lumière des écrans et des lampes sur les plateaux ; poussière en suspension.
- **Reflets du sol** (niveau haut) : rendu miroir au tiers de la définition, flouté par mipmaps, avec un effet
  de Fresnel. Sans eux, le sol reste mat et sombre.
- **Serveur et écouteurs** : socle à arêtes lumineuses ; baies à porte vitrée, cadre, poignée et
  bandeau d'état. Les deux écouteurs (agents et console) sont des modules réseau bas posés sur le
  socle, en métal anodisé sombre, avec une fente lumineuse (liseré et voile animé, plus intense quand
  le trafic entre) où arrivent les connexions. Les connexions des postes convergent en faisceau vers
  la fente des agents, puis deux troncs mènent aux baies. Anneaux du relais affinés.
- **Ouverture** : pointeur de souris extrudé, dessus blanc et tranche graphite (le liseré sombre
  d'un curseur), toujours tourné vers la caméra ; onde au clic. Les fauteuils sont repoussés sur la
  droite des bureaux et tournés : en vue plongeante, leur dossier ne passe plus devant les écrans.
- **Ciel** : dôme en dégradé très sombre qui suit la caméra, brouillard au loin.
- **Éditeur** : « édité par Pulse myIT » au
  pied de page, et dans la scène un totem à côté du serveur qui porte le logo vectoriel
  (`pulse-myit.svg`, inclus dans `scene.js` et dessiné en texture, ce qui fonctionne aussi en `file://`).
- **Flux** : paquets lumineux avec traînée sur chaque connexion sortante, paquets dans les deux sens
  sur la session, colonne de lumière du relais. Le refus de l'IP hors liste : le paquet rouge
  accélère, frappe l'écouteur de la console (onde rouge sur le voile), retombe en étincelles. Les
  tentatives vers l'organisation voisine laissent une traînée et s'écrasent sur la cloison.
- **Écran des fonctions** : canvas 2048 × 1280, deux toiles et deux textures qui alternent. Un
  changement d'onglet peint la nouvelle toile une fois et l'envoie une fois au GPU ; l'ouverture en
  cercle se fait dans le shader de l'écran. Au défilement rapide, seul le dernier onglet atteint est
  peint (au plus un toutes les 120 ms), et un clic sur un onglet saute directement à sa position au
  lieu de faire défiler les autres (mesuré : 10 à 15 ms pour l'image du changement, GPU intégré
  Intel, niveau moyen) ; au niveau moyen et haut, les zones vivantes (minuteur
  de session, curseur, barres de progression, curseur de saisie, ligne de journal) sont redessinées
  toutes les 90 ms et seules ces zones sont recopiées sur la texture.
- **Caméra** : interpolation de Hermite (Catmull-Rom) entre les images clés sur la cible, la distance
  (en logarithme), les angles, le décalage du sujet, la focale et la netteté ; arrêt franc sur
  l'ouverture, l'écran des fonctions et la vue finale. Focale propre à chaque plan, parallaxe au
  pointeur plus marquée sur les vues larges. À l'ouverture, le pointeur clique puis sort de l'image,
  et la caméra descend vers le parc.
- **Post-traitement** (une passe finale) : profondeur de champ hors du sujet, flou radial des
  traversées, étalonnage (courbe en S, ombres vers le bleu de la marque), vignettage, grain ;
  l'étalonnage s'applique dès l'ouverture. Halo réservé aux sources lumineuses.
- **Pas de fond quadrillé** : nuit, sol laqué.
- **Typographie** : Archivo (largeur 74 à 80 %, graisse 800 à 900), IBM Plex Sans, IBM Plex Mono.
- **Texte toujours en HTML** par-dessus la scène, étiquettes 3D (organisations, écouteurs) en HTML
  projeté, 12,5 px minimum, masquées quand elles passeraient sous la colonne de texte.
- **Nom** : le produit s'appelle Pulse RMM. `PRODUCT_NAME = 'Pulse RMM'` en tête du `<head>`, injecté partout (page, titre, console
  dessinée dans les écrans).
- **Liens** : `href="#"` avec `data-todo`.
- **Fichiers** : `index.html` (page, styles, script de page), `scene.js` (scène), `ecrans.js` (écrans
  des fonctions et petits écrans du parc en canvas, servent aussi au repli), `captures/` (captures de la
  console), `stills/` (images fixes produites depuis la scène), copies du
  symbole, logo de l'éditeur. Les scripts sont classiques (pas des modules) pour rester chargeables en `file://`.

## Niveaux de qualité

| | bas | moyen | haut |
|---|---|---|---|
| Pixel ratio plafond | 1 | 1,25 | 1,5 |
| MSAA | aucun (FXAA simplifié) | 2× | 4× |
| Halo | quart de définition | demi | demi |
| Reflets du sol | non | non | oui (tiers de définition) |
| Profondeur de champ | non | oui | oui |
| Poussière | non | 180 points | 420 points |
| Touches de clavier | texture | instances | instances |
| Écran des fonctions animé | non | oui | oui |
| Petits écrans du parc | 512 px | 768 px | 1024 px |

Choix au chargement, d'après le nom du GPU (`WEBGL_debug_renderer_info`) : carte NVIDIA ou Radeon
dédiée → haut ; rendu logiciel → bas ; téléphone → bas (moyen pour les GPU Apple et Adreno récents) ;
le reste (Intel, GPU Apple des Mac) → moyen. Ensuite, toutes les 45 images, si la moyenne dépasse
18,5 ms ou si une image sur quatre dépasse 21 ms, la page retire un réglage, dans l'ordre : les
reflets, de la définition (par 0,25), la profondeur de champ, la poussière, l'animation de l'écran des
fonctions, l'anticrénelage, le halo, puis encore de la définition. Une machine lente descend ainsi en
quelques secondes jusqu'à ce qu'elle tienne 60 i/s. `?q=bas`, `?q=moyen` ou `?q=haut` force un niveau
et coupe l'adaptation.

Au chargement, tous les shaders sont compilés et un rendu complet est fait hors écran (cibles des
reflets et du halo allouées, textures envoyées) : aucun effet ne fige l'animation la première fois
qu'il apparaît au défilement. Mesure à froid sur tout le parcours (390 images, RTX 5080, niveau haut) :
image la plus longue 12,5 ms, contre 104 ms avant la précompilation.

## Repli

Sans WebGL 2, avec `prefers-reduced-motion`, sans JavaScript, si jsDelivr ne répond pas, ou avec
`?statique` dans l'adresse : la scène n'est pas chargée. Chaque passage affiche une image fixe de la
scène (`stills/*.webp`, 1600 × 1000, rendues en double définition au niveau haut, 580 Ko en tout) et les fonctions
s'affichent sur un écran 2D (les mêmes captures, peintes par `ecrans.js`), à côté des mêmes huit onglets. Rien ne bouge en mouvement réduit.

Pour régénérer une image fixe : `index.html?still=<image clé>&w=1600&h=1000&dpr=2` (voir `KEYS` dans
`scene.js`), puis capture de la fenêtre.

## Performances

- **Poids** : page 70 Ko (19 Ko gzip), `scene.js` 112 Ko (33 Ko), `ecrans.js` 19 Ko ;
  three.js 690 Ko (172 Ko gzip) plus sept modules complémentaires ; polices 190 Ko (woff2). La scène ne télécharge
  que les huit captures de la console (650 Ko en tout, WebP). Les images fixes (580 Ko en tout) ne se chargent qu'en mode
  repli.
- **Scène** : environ 100 appels de dessin et 370 000 triangles (vue d'ensemble, niveau haut), dont
  une bonne part pour les touches et les feuillages ; géométrie statique fusionnée par matériau.
- **Garde-fous** : niveaux et baisse automatique ci-dessus ; rendu arrêté quand les chapitres 3D sont
  hors écran et quand l'onglet est caché ; reflets rendus seulement sur les plans du parc.
- **Mesures** (Chromium, 2026-12-02 ; travail complet d'une image : défilement, mise à jour, rendu
  synchronisé avec le GPU ; 260 images sur 65 positions réparties sur tout le parcours 3D ; niveau
  forcé par `?q=`) :

| GPU | Niveau | Définition | Moyenne | Médiane | p95 |
|---|---|---|---|---|---|
| NVIDIA RTX 5080 | bas | 1440 × 900 | 1,2 ms | 1,0 ms | 1,9 ms |
| NVIDIA RTX 5080 | moyen | 1440 × 900 | 1,5 ms | 1,4 ms | 2,1 ms |
| NVIDIA RTX 5080 | haut | 1440 × 900 | 2,0 ms | 2,1 ms | 2,7 ms |
| NVIDIA RTX 5080 | moyen | 1800 × 1125 (1440 Retina) | 1,8 ms | 1,6 ms | 3,8 ms |
| NVIDIA RTX 5080 | haut | 2520 × 1575 (1440 Retina) | 3,2 ms | 3,1 ms | 4,3 ms |
| Intel Graphics (Arrow Lake, intégré) | bas | 1440 × 900 | 5,6 ms | 5,5 ms | 6,5 ms |
| Intel Graphics (Arrow Lake, intégré) | moyen | 1440 × 900 | 8,5 ms | 8,6 ms | 9,4 ms |
| Intel Graphics (Arrow Lake, intégré) | haut | 1440 × 900 | 11,1 ms | 11,6 ms | 12,6 ms |
| Intel Graphics (Arrow Lake, intégré) | moyen | 1800 × 1125 (1440 Retina) | 11,1 ms | 11,2 ms | 12,3 ms |
| Intel Graphics (Arrow Lake, intégré) | haut | 2520 × 1575 (1440 Retina) | 22,3 ms | 22,9 ms | 25,6 ms |

  Le GPU intégré, qui reçoit le niveau moyen, tient 60 i/s en 1440 × 900 et en Retina. Forcé au
  niveau haut en Retina, il dépasse le budget ; la baisse automatique retire alors les reflets puis
  de la définition. Les fréquences d'images n'ont pas pu être relevées directement : Chromium sans
  interface bride `requestAnimationFrame`, d'où la mesure du travail par image. Le GPU Intel a été
  piloté par ANGLE sur Vulkan (Mesa).
- **Ouverture** (2026-12-03, même méthode, Intel Arrow Lake, niveau moyen, 1440 × 900, 150 images par
  position) : 10,1 à 11,2 ms en moyenne au repos, au clic et au départ vers le parc.
- **Ouverture vérifiée** à 360, 390, 820, 1024, 1153, 1440 et 1920 px (pointeur hors de la colonne
  de texte), et en vue large aux niveaux bas, moyen et haut : aucun élément ne masque les écrans.
- **Vérifié** en Chromium à 1440, 1920 et 390 px (plusieurs positions par chapitre, dont la traversée
  du cadre), en mouvement réduit et en repli forcé : aucune erreur JavaScript, pas de défilement
  horizontal, longueurs inchangées.

## Limites

- Safari et Firefox non vérifiés (`importmap`, `position: sticky`, propriété CSS `translate`).
- Aucun téléphone réel mesuré : la mise en page 390 px est vérifiée, pas la fluidité sur un GPU mobile.
- La page ne charge rien d'un tiers, polices comprises. Le serveur (`serve.mjs`) pose une politique de
  contenu (`script-src 'self'` plus les empreintes des scripts en ligne, calculées à chaque réponse ;
  `font-src 'self'` ; `style-src 'self' 'unsafe-inline'`, la page ayant des styles en ligne) et
  les en-têtes `X-Frame-Options`, `Referrer-Policy`, `Cross-Origin-Opener-Policy`, `Permissions-Policy`.
  Un nouveau module de `three/addons` se copie dans `vendor/three/` avec ses dépendances, et son
  empreinte s'ajoute à `integrity.json`.
- Les textes dessinés dans les écrans 3D ne sont pas accessibles en eux-mêmes ; leur contenu est dit
  en HTML à côté, et la page signale que ce sont des dessins.
- Le choix du niveau se fonde sur le nom du GPU ; un navigateur qui le masque reçoit le niveau
  moyen, puis la baisse automatique s'applique.
- Les reflets du sol ne sont qu'au niveau haut ; aux autres niveaux, le sol est mat.
- `window.__pulseRmm` et `window.__pulseRmmPerf` restent exposés pour refaire les mesures.
- Le texte de l'ouverture, hormis l'indication de défilement, attend sa reprise.
- `pulse-myit.svg` est le logo de l'éditeur, repris d'une maquette interne Pulse myIT (texte passé
  en clair pour le fond sombre) ; il n'est pas sous licence libre comme le reste de la page.
- Cibles des liens (`data-todo`) et version anglaise à décider.
- Pages juridiques (`juridique/`, issues #142 à #146) : en vigueur au 10 décembre 2026, en français
  seulement ; statut et modification dans `docs/exploitation/pages-juridiques.md`.
