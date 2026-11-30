# ADR 0016 — Aide utilisateur intégrée à la console, dans un paquet sans dépendance

- **Statut :** acceptée
- **Date :** 30 novembre 2026
- **Points du CDC :** O5 (console utilisable au quotidien par un technicien), E7 (la documentation
  d'exploitation reste dans `docs/exploitation/`), S11 (aucun secret en argument) ; ADR 0015 (installeurs
  depuis la console)

## Contexte

L'ADR 0015 permet à un technicien d'installer un agent **depuis la console seule**, sans accès au dépôt
ni à Sève. Mais toute la documentation est dans `docs/exploitation/`, écrite pour l'exploitant : elle
mêle l'installation d'un poste à la construction des paquets, aux durcissements systemd et à la
signature. Le technicien n'y a pas accès et n'en a pas besoin.

Il lui faut une aide qui :

- s'affiche **dans la console** (rubrique « Aide »), sans service de plus à héberger ;
- correspond à **la version installée** : le produit est auto-hébergé, une instance en retard ne doit
  pas lire l'aide d'une version qu'elle n'a pas ;
- est en **français et en anglais**, comme toute la console ;
- ne peut pas diverger des commandes que génère « Ajouter un appareil ».

## Options

1. **`@nuxt/content`.** Rendu Markdown complet, recherche. **Refusé par le commanditaire** : un module
   qui tire un arbre de dépendances important (analyseur Markdown, base SQLite embarquée, plugins), donc
   autant de vulnérabilités à suivre, pour quelques pages de texte. Il rend aussi du HTML, qu'il faut
   ensuite garantir sans injection.
2. **Site de documentation séparé (VitePress, Docus).** Un service de plus à héberger. Une instance
   auto-hébergée lirait l'aide de la dernière version publiée, pas la sienne.
3. **Analyseur Markdown du marché (`markdown-it`, `marked`) dans la console.** Même objection de
   dépendances que l'option 1, en plus petit, et même question du HTML produit.
4. **Paquet du monorepo sans dépendance, Markdown restreint, lecteur maison (retenu).**

## Décision

Un paquet **`packages/user-docs`** (`@rmm/user-docs`), sans aucune dépendance d'exécution :

- **`content/<langue>/<page>.md`** : une page par fichier et par langue. Le fichier par langue **est**
  le mécanisme i18n de la prose : la règle « aucune chaîne en dur » vaut pour les gabarits de la console,
  dont les libellés de l'aide (menu, titre de la rubrique, messages) restent dans `i18n/locales/*.json`.
- **`src/catalog.ts`** : liste et ordre des pages, guide d'installation de chaque système.
- **`src/markdown.ts`** : lecteur d'un **Markdown restreint**, environ 200 lignes. Il produit un arbre
  typé : titres de niveau 1 à 3, paragraphes, listes à un niveau, blocs de code (avec attributs
  `clé=valeur`), encadrés `> [!NOTE]` / `> [!TIP]` / `> [!WARNING]`, et dans le texte `code`, **gras** et
  liens. Rien d'autre : pas de HTML, pas d'image, pas de tableau. Toute autre construction est une
  **erreur** relevée par les tests.

La console (`apps/console`) :

- charge les fichiers au **build** par `import.meta.glob(…, { query: '?raw' })` (`app/utils/user-docs.ts`) :
  l'aide est dans l'image `rmm-console`, servie sans appel réseau et construite hors ligne
  (`--network=none`) ;
- rend l'arbre par des composants (`UserDocBlocks.vue`, `UserDocInline.vue`), **jamais par `v-html`** :
  un `<script>` écrit dans une page reste du texte ;
- expose la rubrique **Aide** (`/help`, `/help/<page>`) dans le menu, accessible à toute personne
  connectée, et un lien « Guide d'installation pas à pas » dans « Ajouter un appareil », ouvert dans un
  nouvel onglet pour ne pas fermer la boîte qui montre le jeton une seule fois.

### Liens

Filtrés **par le lecteur**, pas par le rendu : seuls passent une autre page de l'aide (`./linux.md`,
`./linux.md#ancre`, lien qui marche aussi sur GitHub), une ancre de la page (`#ancre`) et une adresse
`https:` sans identifiants (ouverte dans un nouvel onglet, `rel="noopener noreferrer"`). `javascript:`,
`data:`, `http:`, `//hôte`, chemin relatif : erreur, et le texte du lien reste sans lien.

### Commandes : une seule vérité

Les commandes d'installation montrées en exemple par l'aide portent un attribut de bloc :
`rmm-install=<cible>` (clé de `INSTALL_TARGETS`) ou `rmm-verify=<système>`, avec `file=<nom>`. Un test
de la console (`tests/unit/user-docs.spec.ts`) les recalcule avec `buildTargetInstallCommand` /
`buildVerifyCommand` pour une adresse et une empreinte d'exemple (`wss://agents.example.com`,
`0123…cdef`) et l'invite du jeton de chaque langue : une modification de `install-command.ts` qui n'est
pas reportée dans l'aide fait échouer la CI. Le paquet n'importe jamais la console : le test vit côté
console.

### Tests

- Paquet (`pnpm --filter @rmm/user-docs test`) : le lecteur, dont des entrées hostiles (`<script>`,
  `javascript:`, `data:`, identifiants dans l'URL) ; chaque page du catalogue existe dans chaque langue,
  sans erreur de lecture, avec titre et sommaire ; liens vers des pages et des ancres existantes ; **même
  structure** d'une langue à l'autre (niveaux de titres, encadrés, blocs de code et leurs attributs), pour
  qu'une traduction ne perde ni une étape ni une commande.
- Console : commandes d'exemple identiques aux commandes générées, un guide par système proposé à
  l'installation, rendu sans élément créé à partir du texte.

### Cloisonnement (C3)

Non concerné : aucune table, aucune route d'API, rien côté Rust. L'aide est un contenu statique de la
console, le même pour toutes les organisations.

## Conséquences

- Ajouter une page : un fichier par langue dans `content/`, son identifiant dans `USER_DOC_PAGES`. Les
  tests refusent une page présente dans une seule langue ou absente du catalogue.
- Une fonction de la console qui change ce qu'un technicien doit faire (installation, désinstallation,
  autorisations macOS…) met à jour la page concernée dans la même tâche.
- L'aide ne remplace pas `docs/exploitation/` : construction des binaires, serveur, sauvegarde et
  diagnostic du serveur restent là, pour l'exploitant.
- Pas de recherche plein texte ni de captures d'écran dans cette version. Une image, si elle devient
  nécessaire, sera un fichier du dépôt (construction hors ligne) et une extension déclarée du lecteur.
