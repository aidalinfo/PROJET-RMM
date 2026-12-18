# Landing du produit

Page d'accueil de PALMI, reprise de la maquette « landing-palmi » (2026-12-11) : une page statique, sans
scène 3D, sans build ni dépendance npm (paquet `@rmm/landing` du workspace). Elle remplace la landing 3D
de Pulse RMM (three.js, images fixes de la scène, captures animées), retirée avec cette version.

## Lancer

```bash
pnpm --filter @rmm/landing dev      # http://localhost:3000/ (PORT=4000 pour un autre port)
pnpm --filter @rmm/landing test     # liens, polices, écrans, politique de contenu, serveur, site
pnpm --filter @rmm/landing pages    # régénère les pages du site après une retouche de site/
```

`serve.mjs` est un serveur statique en Node pur (`node:http`). Les tests (`tests/`, `node:test`) tournent
dans la CI (`.seve/workflows/checks.yml`).

## Déploiement

Servie sur `https://palmi-project.org` (adresse publique, `SITE_URL` de `serve.mjs`) et `https://rmm.pulsemyit.fr` par le cluster ecoprod (namespace `rmm`, dépôt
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

## Formulaires (issue #205)

Les formulaires `form[data-lead]` (composant `formulaire` de `site/composants.mjs`, pied de page compris) sont activés
par `site.js` : envoi en JSON à `POST /api/public/lead` de la console, qui les relaie à Brevo (clé, listes et
origines côté console : `docs/exploitation/formulaires-site.md`). L'adresse de la console n'est écrite dans aucune page :
`serve.mjs` la lit dans `CONSOLE_URL`, la publie dans `/config.json` et l'ajoute à `connect-src` de la CSP. Chaque formulaire porte le widget ALTCHA (`vendor/altcha`, chargé à l'approche du formulaire, aucun CDN). Sans
`CONSOLE_URL`, le formulaire indique que l'envoi est indisponible ; s'il porte `data-fallback` (formulaires de la page
Tarifs), le message est suivi du courriel de contact au sujet prérempli, de même si la console ne répond pas (réseau,
5xx, délai de 15 s dépassé, défi ALTCHA impossible). `tests/formulaires.test.mjs` exécute `site.js` sur ces cas.
Les boutons « Rejoindre la liste d'attente SaaS » et « Nous contacter » (accueil, Hébergement, Tarifs) mènent aux
sections `#liste-attente` et `#nous-contacter` de la page Tarifs, qui portent ces formulaires (`TARIFS.boutons` de
`site/tarifs.mjs`) ; le courriel de contact reste affiché sous chacun, repli sans script ni console.

## Typographie française (issue #245)

`site/typographie.mjs` est la fonction unique appliquée par le générateur à tout le texte FR (pages, accueil, pages juridiques, données structurées, `<meta>` de description, `llms*.txt`) : espace fine insécable (U+202F) avant `? ! ; »` et après `«`, espace insécable avant `:`. `<code>`, `<pre>`, `<script>`, `<style>`, attributs, adresses et heures restent intacts. `tests/typographie.test.mjs` interdit toute espace sécable avant cette ponctuation hors code.

## Fichiers

- `index.html` : page, styles et script de page (barre qui se fonce au défilement, menu mobile, onglets,
  inclinaison des cartes au pointeur, apparition au défilement). Les icônes et les deux logos PALMI sont des
  symboles SVG en tête du `<body>`.
- `ecrans/*.webp` : écrans de la console tirés de la maquette (SVG vectoriels rendus en 2400 × 1500, 600 Ko
  en tout), **données fictives**. Ce ne sont pas des captures de la vraie console : `tools/landing-captures`
  (qui produit des captures réelles) n'est plus branché sur la page et pourra les remplacer quand la console
  portera l'identité PALMI.
- `palmi.css` : jetons de la marque PALMI (couleurs, polices, mesures), **seule source** des valeurs, liée par
  `index.html`, `en/index.html` et les pages juridiques (issue #169). Une couleur se change là, jamais dans
  une copie : les tests refusent un jeton redéfini dans une page et toute couleur écrite dans
  `juridique/juridique.css`. Les `@font-face` restent dans les pages (préchargées, lues par l'essai de fumée).
- `palmi-tuile.svg` : favicon de la page et des pages juridiques.
- `palmi-logos.svg` : logos inversés (avec et sans signature) des pages juridiques, symboles identiques à
  ceux de `index.html` (vérifié par les tests) ; à reporter si le logo change.
- `vendor/fonts/geist/` : Geist 400, 500, 600 et Geist Mono 400, 500, fichiers non modifiés du paquet npm
  `geist` 1.9.2 (licence SIL OFL 1.1, empreintes dans `integrity.json`, vérifiées par les tests), les mêmes
  que ceux de la console. Geist 400 et 500 sont préchargées.
- `en/index.html` : version anglaise, servie à `/en/` (`/en` y redirige). Même page que `index.html`
  (styles, symboles, script), textes traduits et chemins préfixés par `../` ; le pied prend le logo sans
  signature (le slogan du logo à signature est en français) et mène aux pages juridiques, en français. Les
  écrans restent ceux de la console en français. Toute retouche de `index.html` se reporte dans `en/` :
  les tests comparent styles et symboles des deux pages.
- `partage/palmi-fr.png`, `partage/palmi-en.png` : images Open Graph / Twitter (1200 × 630, < 300 Ko),
  rendues par `node tools/landing-partage/rendre.mjs` (Chrome sans interface, logo et motif tirés de
  `index.html`, police Geist, écran Parc sombre) ; à relancer si le titre change.
- `juridique/` : pages juridiques (issues #142 à #146), au thème de la page d'accueil (issue #169) : en-tête
  aubergine au logo PALMI, pied de la landing, jetons de `palmi.css`, `theme-color` et favicon de la landing,
  sans script. Lecture : 16 px, interligne 1,6, une colonne, cibles de 44 px au téléphone ; contrastes AA
  calculés par les tests.
- `email/rmm-hub.png` : signe des courriels déjà envoyés par la console (#138).

## Site multi-pages (issue #178)

Le site compte, en français puis en miroir anglais sous `/en/` (adresses traduites, `hreflang` en paires) :
l'accueil, le hub `/fonctionnalites/` et une page par fonction réellement livrée dans la console (inventaire,
agent et enrôlement, bureau et terminal à distance, transfert de fichiers, scripts, tâches planifiées,
déploiement de logiciels, correctifs Windows, fenêtres de maintenance, journaux Windows, journal d'audit,
agents IA), `/msp/`, `/securite/`, `/open-source/`, `/hebergement/`, `/tarifs/` (issue #201 : auto-hébergement gratuit,
offre hébergée sur devis, aucun prix chiffré), `/faq/`, `/plan-du-site/` et une vraie 404.

- **Source** : `site/` (hors image). `pages.mjs` est le manifeste, seule liste des pages et de leurs liens
  (fil d'Ariane, fonctions voisines, pages liées) ; `contenu-fr.mjs` et `contenu-en.mjs` les textes ;
  `gabarit.mjs` l'en-tête, le pied, le fil d'Ariane, les balises de partage et le JSON-LD ; `generer.mjs`
  écrit les fichiers.
- **Pas de construction au déploiement** : les pages produites sont engagées et servies telles quelles.
  Après une retouche de `site/`, lancer `pnpm --filter @rmm/landing pages` (sur un runner :
  `seve run -- 'pnpm --filter @rmm/landing pages'` puis rapatrier) ; `tests/site.test.mjs` refuse un fichier
  qui diffère de ce que produit le générateur.
- **Accueil** : `index.html` et `en/index.html` restent écrits à la main ; seules leurs zones balisées
  `<!-- site:en-tete -->`, `<!-- site:pied -->` et `<!-- site:donnees -->` (JSON-LD) sont réécrites.
- **Gabarit** (designeuse, 13/12/2026) : bandeau aubergine avec fil d'Ariane (lien retour seul au
  téléphone), sur-titre, h1 et sous-titre ; bloc « En bref » (réponse directe, 60 mots au plus) ; cartes
  entièrement cliquables par le lien du titre ; « Autres fonctions » (trois cartes) en fin de page fonction ;
  barre toujours foncée, tiroir mobile pleine hauteur dès 1100 px (la barre elle-même : voir « Navigation » ci-dessous) ; pied
  à quatre colonnes (Produit, Fonctions, Communauté, Informations légales), plan du site en bas ; 404 à
  trois liens. L'accueil garde son en-tête validé (#167) et partage le pied.
- **Pages intérieures** : `site.css` (partie « Commun » identique aux styles de l'accueil, vérifiée par les
  tests ; jetons de `palmi.css` seulement), `site.js` (sous-menu, tiroir mobile, focus piégé), `icones.svg`
  (symboles tirés de `index.html`). Chemins absolus depuis la racine (`/msp/`), adresses absolues par
  `{{SITE_URL}}`.
- **SEO et GEO** : title, meta description, h1 et canonique uniques ; JSON-LD `Organization`, `WebSite`,
  `SoftwareApplication` (sans note ; une seule offre, l'auto-hébergement à 0 EUR, et `softwareVersion` par le
  jeton `{{VERSION}}`, que `serve.mjs` remplace par la version de `package.json`, copié dans l'image ; issue #201), `WebPage` + `BreadcrumbList`, `FAQPage` ; `sitemap.xml` (avec
  alternatives hreflang et `lastmod` : date `maj` de chaque page dans `pages.mjs`, à relever quand son texte change), `robots.txt` (robots d'IA nommés), `llms.txt` et `llms-full.txt`, produits par le
  générateur et servis avec `{{SITE_URL}}` remplacé. Chaque page s'ouvre sur une réponse directe.
- **Serveur** : `/msp` redirige vers `/msp/` (301) ; une adresse inconnue reçoit `404.html` (ou
  `en/404.html` sous `/en/`) avec le code 404.
- **Captures** avant/après en 375, 768 et 1280 px, menus ouverts : `.seve/workflows/landing-site-captures.yml`
  (`tools/landing-captures/site.sh`).

## Partage et langues (issue #167)

Chaque page porte `link rel=canonical`, `hreflang` (`fr`, `en`, `x-default` vers le français), les balises
`og:*` (titre, description, URL, image et ses dimensions, `og:locale` et `og:locale:alternate`) et
`twitter:*` (`summary_large_image`). Les adresses absolues ne sont écrites nulle part : les pages portent le
jeton `{{SITE_URL}}`, que `serve.mjs` remplace à chaque réponse par `SITE_URL` (`https://palmi-project.org`,
seule source), ou par `LANDING_SITE_URL` si elle est posée (autre domaine, préproduction).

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

## Documentation d'auto-hébergement (#211)

Treize pages en français sous `/documentation/` et leur miroir anglais sous `/en/docs/` : prérequis,
installation, premier administrateur, ajout d'un appareil (Windows, Linux, macOS, Android), déploiement
en masse, mises à jour, sauvegarde et restauration, dépannage. Elles sont générées comme les autres pages :
le contenu vit dans `site/docs-fr.mjs`, `site/docs-en.mjs` et `site/docs-commun.mjs` (commandes partagées),
le manifeste dans `site/pages.mjs` ; on ne retouche jamais le HTML.

- **Téléchargements des agents** : l'adresse du serveur de releases publiques, la version et les identifiants
  de canaux sont dans **un seul fichier**, `site/telechargements.mjs`. Pour publier une nouvelle version,
  changer `RELEASES.version` (et le tag) puis `pnpm --filter @rmm/landing pages` ; un test refuse ces
  valeurs écrites ailleurs dans `site/`.
- **Étapes** : chaque page procédurale numérote ses étapes (`<li id="etape-N">`) ; le même tableau alimente
  le JSON-LD `HowTo`. Les dates de mise à jour (`MAJ_DOCS`) sont constantes, pas lues sur l'horloge.
- **Tests** : `tests/docs.test.mjs` (sitemap, JSON-LD, adresses, `llms.txt`, et recoupement des commandes
  avec la CLI `console-admin`, `deploy/compose`, `deploy/backup` et `rmm-agent install`).

## Limites

- Documentation : l'auto-hébergement a sa documentation pas à pas sur le site (`/documentation/`, `/en/docs/`,
  voir ci-dessus) ; les autres liens « Documentation » mènent au dossier `docs/` du dépôt public. « Nous
  contacter » mène à la section offre hébergée et à hello@pulsemyit.fr (#178).
- Les pages juridiques nomment encore le service « Pulse RMM » : leur texte attend le nom arrêté.
- Pages juridiques en français seulement, liées depuis la version anglaise avec `hreflang="fr"`.

## Navigation (issue #237)

L'en-tête est le même sur l'accueil et les pages intérieures, en français et en anglais : **une seule source**,
`site/navigation.mjs`, rendue par `header()` de `site/gabarit.mjs`. Elle suit la spécification de la designeuse
(« nouvelle barre de navigation v1 », 18/12/2026) : **Produit** (méga-menu à trois colonnes, Accès à distance,
Automatiser, Voir et tracer, avec encart), **Solutions**, **Comparer**, **Ressources** (menus simples) et
**Tarifs** (lien direct) ; à droite, la langue, « Voir le code » et « Installer PALMI » (vers la documentation
d'installation). Ajouter une page à un menu se fait dans `navigation.mjs`, puis `pnpm --filter @rmm/landing pages` ;
`tests/site.test.mjs` refuse une page du manifeste hors de la navigation (à un clic de ses pages d'index près) et
tout écart d'en-tête entre deux pages d'une langue.

- **Comparer** n'apparaît que si la page `comparatifs` existe au manifeste (issue #212) ; ses entrées sont les
  pages dont le parent est `comparatifs`.
- **Interaction** : l'entrée d'un menu est un lien vers sa page d'index (le site marche sans script ; le panneau
  s'ouvre alors au survol ou au focus, en CSS) ; `site.js` la change en bouton `aria-expanded` (motif
  « disclosure ») : clic, Entrée ou Espace, jamais le survol seul, un seul menu ouvert, Échap rend le focus,
  clic ailleurs ou focus qui sort ferment, flèche bas entre dans le panneau.
- **Tiroir** sous 960 px : plein écran, accordéon à un seul groupe ouvert (celui de la page courante d'abord),
  boutons fixés en bas puis la langue, page bloquée, focus piégé.
- **Styles** : `nav.css`, jetons de `palmi.css` seulement. Recherche dans le site : hors v1.
