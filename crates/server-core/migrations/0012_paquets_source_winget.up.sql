-- Source winget d'une version (défaut X1, ADR 0005) : l'agent passe `--source winget` par défaut, ou
-- la source précisée ici (ex. `msstore` pour une application du Microsoft Store). Réservée aux
-- versions winget ; NULL : non précisée.
ALTER TABLE rmm.package_versions
    ADD COLUMN winget_source text
        CHECK (winget_source IS NULL OR char_length(winget_source) BETWEEN 1 AND 100),
    ADD CONSTRAINT package_versions_winget_source_kind CHECK (kind = 'winget' OR winget_source IS NULL);
