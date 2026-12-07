-- Retour à l'état précédent. Les passages en attente (`queued`) sont clos hors ligne.
UPDATE rmm.command_results SET status = 'offline' WHERE status = 'queued';
DROP INDEX rmm.command_results_queued_idx;
ALTER TABLE rmm.command_results
    DROP CONSTRAINT command_results_status_check,
    ADD CONSTRAINT command_results_status_check CHECK (
        status IN ('pending', 'running', 'completed', 'timed_out', 'cancelled', 'failed', 'offline')
    ),
    DROP COLUMN dispatched_at;
ALTER TABLE rmm.command_jobs
    DROP COLUMN catchup_until,
    DROP COLUMN scheduled_task_id;
DROP TABLE rmm.scheduled_tasks;
