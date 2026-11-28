-- Suppression logique des machines (ADR 0012) : retirer une machine du parc ne détruit plus son
-- historique (résultats d'exécution, états dans les déploiements et les campagnes, audit).
-- - `deleted_at` : présente, la machine est retirée du parc ; elle disparaît des listes, des
--   recherches, des compteurs et des cibles, et la passerelle la traite comme un agent inconnu.
-- - L'unicité de l'identité d'agent ne vaut plus que pour les machines du parc : le même poste
--   (même clé) réenrôlé par un jeton devient une NOUVELLE machine, l'ancienne garde son historique.
--   C4 devient « une seule machine active par clé d'agent ».
-- - `group_id` peut devenir NULL pour une machine retirée seulement : un groupe vidé de ses machines
--   actives reste supprimable (la suppression du groupe détache les machines retirées qui le
--   citaient encore). Clé étrangère composite MATCH SIMPLE : non vérifiée quand `group_id` est NULL.
ALTER TABLE rmm.machines
    ADD COLUMN deleted_at timestamptz,
    ALTER COLUMN group_id DROP NOT NULL,
    ADD CONSTRAINT machines_group_unless_deleted CHECK (deleted_at IS NOT NULL OR group_id IS NOT NULL),
    DROP CONSTRAINT machines_agent_id_key;

CREATE UNIQUE INDEX machines_active_agent_id_idx ON rmm.machines (agent_id) WHERE deleted_at IS NULL;
