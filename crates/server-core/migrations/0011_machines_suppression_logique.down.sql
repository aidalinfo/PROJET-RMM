-- Retour arrière : les machines retirées (et, par cascade, leur historique) sont supprimées pour
-- de bon, comme avant cette migration ; l'unicité de l'identité d'agent redevient absolue.
DELETE FROM rmm.machines WHERE deleted_at IS NOT NULL;
DROP INDEX rmm.machines_active_agent_id_idx;
ALTER TABLE rmm.machines
    ADD CONSTRAINT machines_agent_id_key UNIQUE (agent_id),
    DROP CONSTRAINT machines_group_unless_deleted,
    ALTER COLUMN group_id SET NOT NULL,
    DROP COLUMN deleted_at;
