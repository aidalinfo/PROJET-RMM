# Preuves des comparatifs : prix PALMI du 22/12/2026 (issue #328)

La grille PALMI a changé le 22/12/2026. **La source des montants PALMI cités par les comparatifs est désormais
`apps/landing/site/tarifs.mjs`** : les textes (`vs-fr.mjs`, `vs-en.mjs`, `vs-grille.json`) écrivent des jetons
`{{P:…}}`, remplacés à la génération.

Conséquences sur les preuves déjà engagées, qui ne sont pas modifiées :

- les captures PALMI du 18/12/2026 (`../2026-12-18/palmi/` et `palmi-en/`) montrent l'**ancienne** grille
  (1,50 €) : elles ne prouvent plus les montants. Les trois extraits qui citaient 1,50 € sont retirés de la
  grille (`vs-grille.json`) ; les autres extraits restent ;
- les lignes relues de `../2026-12-18/PREUVES-LIGNE-A-LIGNE.md` ne citent aucun montant PALMI : les cellules
  et réponses de prix PALMI des comparatifs n'y ont pas de ligne. Seules les deux lignes de grille « Prix »
  (n° 335 et 336) et la ligne EN « Offre hébergée en France » (n° 334) changent, régénérées par les scripts et
  marquées « non relue » ;
- les phrases de prix publiées après #328 **n'ont pas été relues** par la revue du 19/12/2026 ni par un juriste ;
- les prix des concurrents, leurs sources et leur date de vérification (19/12/2026) sont inchangés.

À faire après la publication de la nouvelle grille sur le site : capturer les pages Tarifs, Hébergement et FAQ
publiées, les ranger ici et les citer comme preuves des montants.
