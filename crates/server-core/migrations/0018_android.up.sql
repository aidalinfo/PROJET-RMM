-- Agent Android (lot 13, ADR 0020) : un téléphone ou une tablette est une machine du parc.
--   - famille de système `android` pour les machines et les versions publiées (seul le binaire,
--     l'APK, se publie pour Android : la contrainte `agent_releases_kind_os_check` de 0014 réserve
--     déjà les paquets deb et rpm à Linux) ;
--   - état de cible `awaiting_user` : APK téléchargé et vérifié, installation demandée à
--     l'utilisateur du téléphone (Android exige sa confirmation). C'est un état **en vol**, comme
--     `verified` : le jeton de téléchargement peut rester posé, l'index des cibles en vol le couvre.

ALTER TABLE rmm.machines DROP CONSTRAINT machines_os_family_check;
ALTER TABLE rmm.machines ADD CONSTRAINT machines_os_family_check
    CHECK (os_family IN ('windows', 'linux', 'macos', 'android'));

ALTER TABLE rmm.agent_releases DROP CONSTRAINT agent_releases_os_family_check;
ALTER TABLE rmm.agent_releases ADD CONSTRAINT agent_releases_os_family_check
    CHECK (os_family IN ('windows', 'linux', 'macos', 'android'));

ALTER TABLE rmm.agent_update_targets DROP CONSTRAINT agent_update_targets_status_check;
ALTER TABLE rmm.agent_update_targets ADD CONSTRAINT agent_update_targets_status_check CHECK (
    status IN ('pending', 'sent', 'downloading', 'verified', 'awaiting_user', 'succeeded',
               'rejected', 'rolled_back', 'unsupported', 'failed', 'skipped', 'cancelled')
);

-- Contrainte de table anonyme de 0007 (jeton seulement en vol) : son nom par défaut dépend de
-- l'ordre de création des contraintes de table ; on la retrouve par sa définition.
DO $$
DECLARE
    found record;
BEGIN
    FOR found IN
        SELECT conname FROM pg_constraint
        WHERE conrelid = 'rmm.agent_update_targets'::regclass AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%status%'
          AND pg_get_constraintdef(oid) LIKE '%download_token_hash IS NULL%'
    LOOP
        EXECUTE format('ALTER TABLE rmm.agent_update_targets DROP CONSTRAINT %I', found.conname);
    END LOOP;
END
$$;
ALTER TABLE rmm.agent_update_targets ADD CONSTRAINT agent_update_targets_token_in_flight_check
    CHECK (status IN ('sent', 'downloading', 'verified', 'awaiting_user')
           OR download_token_hash IS NULL);

DROP INDEX rmm.agent_update_targets_inflight_idx;
CREATE INDEX agent_update_targets_inflight_idx ON rmm.agent_update_targets (campaign_id)
    WHERE status IN ('sent', 'downloading', 'verified', 'awaiting_user');
