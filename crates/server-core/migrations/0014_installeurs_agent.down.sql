-- Retour à 0013 : les paquets Linux publiés disparaissent du catalogue (aucune campagne ne les
-- cite) ; leurs fichiers restent dans le dépôt des binaires, orphelins.
DELETE FROM rmm.agent_releases WHERE kind <> 'binary';
DROP INDEX rmm.agent_releases_active_idx;
ALTER TABLE rmm.agent_releases
    DROP CONSTRAINT agent_releases_kind_os_check,
    DROP COLUMN kind;
CREATE UNIQUE INDEX agent_releases_active_idx
    ON rmm.agent_releases (version, os_family, arch) WHERE retired_at IS NULL;
