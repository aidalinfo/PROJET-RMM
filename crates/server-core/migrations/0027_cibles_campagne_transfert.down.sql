-- Retour à la clé de 0007. Les cibles de campagne restées à l'organisation d'origine d'une machine
-- transférée depuis 0027 n'y entrent plus : elles sont supprimées (historique de campagne de
-- l'organisation d'origine perdu pour ces seules machines).
ALTER TABLE rmm.agent_update_targets DROP CONSTRAINT agent_update_targets_machine_id_fkey;
DELETE FROM rmm.agent_update_targets t
WHERE NOT EXISTS (SELECT 1 FROM rmm.machines m
                  WHERE m.organization_id = t.organization_id AND m.id = t.machine_id);
ALTER TABLE rmm.agent_update_targets ADD CONSTRAINT agent_update_targets_organization_id_machine_id_fkey
    FOREIGN KEY (organization_id, machine_id)
        REFERENCES rmm.machines (organization_id, id) ON UPDATE CASCADE ON DELETE CASCADE;
