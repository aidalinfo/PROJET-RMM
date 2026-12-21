-- Fin de contrat d'une organisation qui a reçu des machines transférées (issue #302).
--
-- L'historique d'une machine reste à l'organisation d'origine quand la machine change
-- d'organisation (ADR 0004, C4) : résultats d'exécution, cibles de déploiement, cibles de campagne.
-- Ces trois tables référençaient pourtant la machine par une clé à une colonne en
-- `ON DELETE CASCADE` : la purge de fin de contrat de l'organisation d'arrivée, qui supprime ses
-- machines, supprimait par cascade l'historique de l'organisation d'origine, sans le compter ni
-- l'auditer.
--
-- La clé vers la machine est retirée, comme pour `terminal_recordings` et `machine_help_requests`.
-- Chaque ligne garde sa clé vers son parent de la même organisation (`command_jobs`, `deployments`,
-- `agent_update_campaigns`) : la purge les supprime par ce parent, et une ligne ne peut pas être
-- créée pour un parent supprimé. Les requêtes qui lisent la machine d'une de ces lignes la
-- joignent déjà par `LEFT JOIN` (ou sous-requête) sur `(organization_id, id)` : une machine absente
-- donne un nom vide.

DO $$
DECLARE
    found record;
BEGIN
    FOR found IN
        SELECT conrelid::regclass AS tbl, conname FROM pg_constraint
        WHERE contype = 'f'
          AND confrelid = 'rmm.machines'::regclass
          AND conrelid IN ('rmm.command_results'::regclass, 'rmm.deployment_targets'::regclass,
                           'rmm.agent_update_targets'::regclass)
    LOOP
        EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', found.tbl, found.conname);
    END LOOP;
END
$$;
