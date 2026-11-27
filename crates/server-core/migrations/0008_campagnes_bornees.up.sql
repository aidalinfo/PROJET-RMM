-- Campagnes de mise à jour d'agent bornées dans le temps (CDC §4.3 mécanisme 7 ; ADR 0007).
-- Une machine hors ligne restait `pending` indéfiniment et sa campagne `running` pour toujours.
-- Chaque campagne a désormais une échéance (`deadline_at`, 7 jours après la création par défaut) :
-- à l'échéance, le planificateur passe ses machines non terminées en `cancelled` et la campagne
-- en `expired`. Les campagnes existantes reçoivent l'échéance par défaut.

ALTER TABLE rmm.agent_update_campaigns ADD COLUMN deadline_at timestamptz;
UPDATE rmm.agent_update_campaigns SET deadline_at = created_at + interval '7 days';
ALTER TABLE rmm.agent_update_campaigns ALTER COLUMN deadline_at SET NOT NULL;
ALTER TABLE rmm.agent_update_campaigns
    ADD CONSTRAINT agent_update_campaigns_deadline_check CHECK (deadline_at > created_at);

ALTER TABLE rmm.agent_update_campaigns DROP CONSTRAINT agent_update_campaigns_status_check;
ALTER TABLE rmm.agent_update_campaigns ADD CONSTRAINT agent_update_campaigns_status_check
    CHECK (status IN ('running', 'stopped', 'completed', 'cancelled', 'expired'));

-- Campagnes en cours arrivées à échéance (planificateur).
CREATE INDEX agent_update_campaigns_deadline_idx
    ON rmm.agent_update_campaigns (deadline_at) WHERE status = 'running';
