-- Retour à 0007 : les campagnes expirées redeviennent « annulées » (même effet : plus rien n'est
-- envoyé), puis l'échéance disparaît.
DROP INDEX IF EXISTS rmm.agent_update_campaigns_deadline_idx;
UPDATE rmm.agent_update_campaigns SET status = 'cancelled' WHERE status = 'expired';
ALTER TABLE rmm.agent_update_campaigns DROP CONSTRAINT agent_update_campaigns_status_check;
ALTER TABLE rmm.agent_update_campaigns ADD CONSTRAINT agent_update_campaigns_status_check
    CHECK (status IN ('running', 'stopped', 'completed', 'cancelled'));
ALTER TABLE rmm.agent_update_campaigns DROP CONSTRAINT agent_update_campaigns_deadline_check;
ALTER TABLE rmm.agent_update_campaigns DROP COLUMN deadline_at;
