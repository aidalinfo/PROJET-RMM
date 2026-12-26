# Preuves des comparatifs

**Aucune copie complète d'une page ou d'un document d'un autre éditeur ne va dans le dépôt.** Les originaux
sont conservés à part.

Dans un dossier `concurrents/`, chaque page relevée est un fichier texte court, au nom de l'original :

```
Source : <adresse>
Relevé : <date>
SHA-256 de l'original : <empreinte>
Passages cités (original complet conservé hors du dépôt) :

<passage>
```

- Seuls les passages cités par les preuves sont gardés, aussi courts que possible, mot pour mot et chacun d'un
  seul tenant.
- Ni PDF ni capture d'écran : leur ligne (adresse, date, empreinte de l'original) va dans le README du dossier
  daté.
- Une nouvelle citation se reprend de l'original, jamais de mémoire.

`apps/landing/tests/preuves.test.mjs` refuse tout autre fichier dans un dossier `concurrents/` et tout fichier
de plus de 8 Ko.

Les pages de PALMI et de ses versions (`palmi*/`, `agents/`, `captures/`) ne sont pas concernées.
