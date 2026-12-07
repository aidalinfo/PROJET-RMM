-- Transfert d'une machine vers une autre organisation (C4, issue #2) : les cibles de campagne de
-- mise à jour restent à l'organisation d'origine, closes, comme son historique (ADR 0004), à
-- l'image de `deployment_targets` et `command_results`.
--
-- La clé de 0007 `(organization_id, machine_id) → machines ON UPDATE CASCADE` réécrivait
-- l'organisation de la cible au transfert, ce qui violait la clé vers la campagne de l'organisation
-- d'origine : toute machine déjà visée par une campagne devenait intransférable. La cible ne
-- référence plus que la machine ; le cloisonnement reste assuré par la clé vers la campagne
-- (`organization_id, campaign_id`) et par les jointures `m.organization_id = t.organization_id`
-- des requêtes qui servent la machine.

DO $$
DECLARE
    found record;
BEGIN
    FOR found IN
        SELECT conname FROM pg_constraint
        WHERE conrelid = 'rmm.agent_update_targets'::regclass AND contype = 'f'
          AND confrelid = 'rmm.machines'::regclass
    LOOP
        EXECUTE format('ALTER TABLE rmm.agent_update_targets DROP CONSTRAINT %I', found.conname);
    END LOOP;
END
$$;

ALTER TABLE rmm.agent_update_targets ADD CONSTRAINT agent_update_targets_machine_id_fkey
    FOREIGN KEY (machine_id) REFERENCES rmm.machines (id) ON DELETE CASCADE;
