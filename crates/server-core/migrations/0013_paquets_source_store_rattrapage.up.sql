-- Rattrapage des versions du Microsoft Store créées avant le correctif X1 (ADR 0005, décision 4).
-- Avant 0012, l'agent lançait winget sans `--source` : un identifiant du Store (`9NBLGGH4NNS1`, douze
-- caractères majuscules ou chiffres, sans point) s'installait, winget cherchant dans toutes ses
-- sources. Depuis, une version sans `winget_source` reçoit `--source winget` et échouerait : elle
-- prend `msstore`. Une version qui précise déjà sa source dans ses arguments (`--source`, `-s`,
-- `--source=…`) est laissée telle quelle : l'agent n'en ajoute pas.
UPDATE rmm.package_versions
SET winget_source = 'msstore'
WHERE kind = 'winget'
  AND winget_source IS NULL
  AND winget_id ~ '^[0-9A-Z]{12}$'
  AND NOT EXISTS (
      SELECT 1 FROM unnest(install_args) AS arg
      WHERE arg IN ('--source', '-s') OR arg LIKE '--source=%'
  );
