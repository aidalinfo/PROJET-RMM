-- Tâches planifiées : un script de la bibliothèque lancé à intervalle régulier (issue #98, ADR 0029).
--
-- La récurrence est une expression cron à cinq champs, évaluée dans un fuseau IANA explicite. Les
-- machines visées (un groupe, ou une sélection) sont résolues **à chaque passage** : une machine
-- entrée dans le groupe après la création de la tâche est servie au passage suivant. Le corps du
-- script est recopié dans l'exécution au moment du passage (comme une exécution lancée à la main).

CREATE TABLE rmm.scheduled_tasks (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    script_id uuid NOT NULL,
    -- Un groupe, ou une sélection de machines (exclusifs).
    target_group_id uuid,
    target_machine_ids uuid[] NOT NULL DEFAULT '{}',
    context text NOT NULL CHECK (context IN ('system', 'logged_on_user')),
    cron text NOT NULL CHECK (char_length(cron) BETWEEN 9 AND 200),
    timezone text NOT NULL CHECK (timezone <> ''),
    -- Une machine hors ligne au passage est servie si elle revient dans ce délai.
    catchup_minutes integer NOT NULL CHECK (catchup_minutes BETWEEN 0 AND 10080),
    timeout_secs integer NOT NULL CHECK (timeout_secs > 0),
    -- Facultative : les envois n'ont lieu que fenêtre ouverte (dans le délai de rattrapage).
    maintenance_window_id uuid,
    enabled boolean NOT NULL DEFAULT true,
    -- Prochain passage ; NULL quand la tâche est suspendue.
    next_run_at timestamptz,
    last_run_at timestamptz,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (organization_id, id),
    UNIQUE (organization_id, name),
    CHECK ((target_group_id IS NULL) <> (cardinality(target_machine_ids) = 0)),
    CHECK (enabled = (next_run_at IS NOT NULL)),
    FOREIGN KEY (organization_id, script_id)
        REFERENCES rmm.scripts (organization_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (organization_id, target_group_id)
        REFERENCES rmm.machine_groups (organization_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (organization_id, maintenance_window_id)
        REFERENCES rmm.maintenance_windows (organization_id, id) ON DELETE RESTRICT
);

-- Le planificateur ne parcourt que les tâches actives échues.
CREATE INDEX scheduled_tasks_due_idx ON rmm.scheduled_tasks (next_run_at)
    WHERE next_run_at IS NOT NULL;

-- Chaque passage est une exécution ordinaire : provenance (pas de clé étrangère, comme `script_id` :
-- l'historique survit à la suppression de la tâche) et fin du délai de rattrapage.
ALTER TABLE rmm.command_jobs
    ADD COLUMN scheduled_task_id uuid,
    ADD COLUMN catchup_until timestamptz;

CREATE INDEX command_jobs_org_scheduled_idx ON rmm.command_jobs (organization_id, scheduled_task_id)
    WHERE scheduled_task_id IS NOT NULL;

-- `queued` : passage planifié pas encore envoyé (machine hors ligne, fenêtre fermée). Seul le
-- planificateur crée cet état ; une exécution lancée à la main ne met rien en file (lot 2 critère 5).
-- `dispatched_at` : envoi à l'agent, d'où court le délai d'une exécution rattrapée.
ALTER TABLE rmm.command_results
    ADD COLUMN dispatched_at timestamptz,
    DROP CONSTRAINT command_results_status_check,
    ADD CONSTRAINT command_results_status_check CHECK (
        status IN ('queued', 'pending', 'running', 'completed', 'timed_out', 'cancelled', 'failed',
                   'offline')
    );

CREATE INDEX command_results_queued_idx ON rmm.command_results (organization_id, job_id)
    WHERE status = 'queued';
