-- Retour arrière : la source winget précisée est perdue ; l'agent reprend `--source winget` par défaut.
ALTER TABLE rmm.package_versions
    DROP CONSTRAINT package_versions_winget_source_kind,
    DROP COLUMN winget_source;
