# @rmm/user-docs — aide de la console

Pages de la rubrique **Aide** de la console (`/help`), pour les techniciens : installer, mettre à jour,
désinstaller l'agent, dépanner. Décision et garanties : [ADR 0016](../../docs/adr/0016-aide-utilisateur-dans-la-console.md).
La documentation d'exploitation (serveur, construction, sauvegarde) reste dans `docs/exploitation/`.

## Ajouter ou modifier une page

- Une page = `content/fr/<page>.md` **et** `content/en/<page>.md`, même structure (mêmes titres, encadrés
  et blocs de code). L'identifiant de la page va dans `USER_DOC_PAGES` (`src/catalog.ts`), dans l'ordre
  de l'index.
- Première ligne : `# Titre`. Le premier paragraphe sert de sommaire dans l'index.
- Syntaxe acceptée, et rien d'autre : `##` et `###`, paragraphes, listes `-` ou `1.` à un niveau, blocs
  ```` ``` ````, encadrés `> [!NOTE]`, `> [!TIP]`, `> [!WARNING]`, `` `code` ``, `**gras**`, liens vers
  `./autre-page.md`, `./autre-page.md#ancre`, `#ancre` ou `https://…`. Une ancre est le titre en
  minuscules sans accents, mots reliés par `-`.
- Une commande d'installation montrée en exemple porte `rmm-install=<cible>` ou `rmm-verify=<système>`
  et `file=<nom>` après le langage du bloc : la CI la compare à celle que génère la console.

`pnpm --filter @rmm/user-docs test` (par `seve test`) refuse toute construction non prise en charge,
un lien cassé ou une page présente dans une seule langue.
