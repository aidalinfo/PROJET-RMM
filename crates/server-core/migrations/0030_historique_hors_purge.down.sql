-- Retour aux clés à une colonne vers la machine. Les lignes dont la machine n'existe plus
-- (historique d'une organisation d'origine resté après la purge de l'organisation d'arrivée) n'y
-- entrent plus : elles sont supprimées.
DELETE FROM rmm.command_results r
WHERE NOT EXISTS (SELECT 1 FROM rmm.machines m WHERE m.id = r.machine_id);
DELETE FROM rmm.deployment_targets t
WHERE NOT EXISTS (SELECT 1 FROM rmm.machines m WHERE m.id = t.machine_id);
DELETE FROM rmm.agent_update_targets t
WHERE NOT EXISTS (SELECT 1 FROM rmm.machines m WHERE m.id = t.machine_id);

ALTER TABLE rmm.command_results ADD CONSTRAINT command_results_machine_id_fkey
    FOREIGN KEY (machine_id) REFERENCES rmm.machines (id) ON DELETE CASCADE;
ALTER TABLE rmm.deployment_targets ADD CONSTRAINT deployment_targets_machine_id_fkey
    FOREIGN KEY (machine_id) REFERENCES rmm.machines (id) ON DELETE CASCADE;
ALTER TABLE rmm.agent_update_targets ADD CONSTRAINT agent_update_targets_machine_id_fkey
    FOREIGN KEY (machine_id) REFERENCES rmm.machines (id) ON DELETE CASCADE;
