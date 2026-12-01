-- Retour à l'état de 0017. Échoue tant qu'une machine, une version ou une cible porte `android`
-- ou `awaiting_user` : retirer d'abord les téléphones du parc.
DROP INDEX rmm.agent_update_targets_inflight_idx;
CREATE INDEX agent_update_targets_inflight_idx ON rmm.agent_update_targets (campaign_id)
    WHERE status IN ('sent', 'downloading', 'verified');

ALTER TABLE rmm.agent_update_targets DROP CONSTRAINT agent_update_targets_token_in_flight_check;
ALTER TABLE rmm.agent_update_targets ADD CONSTRAINT agent_update_targets_token_in_flight_check
    CHECK (status IN ('sent', 'downloading', 'verified') OR download_token_hash IS NULL);

ALTER TABLE rmm.agent_update_targets DROP CONSTRAINT agent_update_targets_status_check;
ALTER TABLE rmm.agent_update_targets ADD CONSTRAINT agent_update_targets_status_check CHECK (
    status IN ('pending', 'sent', 'downloading', 'verified', 'succeeded', 'rejected',
               'rolled_back', 'unsupported', 'failed', 'skipped', 'cancelled')
);

ALTER TABLE rmm.agent_releases DROP CONSTRAINT agent_releases_os_family_check;
ALTER TABLE rmm.agent_releases ADD CONSTRAINT agent_releases_os_family_check
    CHECK (os_family IN ('windows', 'linux', 'macos'));

ALTER TABLE rmm.machines DROP CONSTRAINT machines_os_family_check;
ALTER TABLE rmm.machines ADD CONSTRAINT machines_os_family_check
    CHECK (os_family IN ('windows', 'linux', 'macos'));
