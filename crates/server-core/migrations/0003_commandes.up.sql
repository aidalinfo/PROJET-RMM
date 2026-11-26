-- Bibliothèque de scripts et exécutions de commandes (lot 2, §4.3 mécanisme 6, annexe C.6).

CREATE TABLE rmm.scripts (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    description text NOT NULL DEFAULT '',
    shell text NOT NULL CHECK (shell IN ('powershell', 'cmd', 'sh', 'bash')),
    body text NOT NULL,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (organization_id, id),
    UNIQUE (organization_id, name)
);

-- Un ordre : auteur, shell, contexte EXPLICITE, script (copié : l'ordre reste ce qui a été exécuté
-- même si le script de la bibliothèque change ensuite). `script_id` n'est qu'une provenance.
CREATE TABLE rmm.command_jobs (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    author text NOT NULL,
    shell text NOT NULL CHECK (shell IN ('powershell', 'cmd', 'sh', 'bash')),
    context text NOT NULL CHECK (context IN ('system', 'logged_on_user')),
    script text NOT NULL,
    script_id uuid,
    timeout_secs integer NOT NULL CHECK (timeout_secs > 0),
    max_output_bytes bigint NOT NULL CHECK (max_output_bytes > 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (organization_id, id)
);

CREATE INDEX command_jobs_org_created_idx ON rmm.command_jobs (organization_id, created_at DESC);

-- Résultat par machine. Il reste à l'organisation de l'ordre, même si la machine change ensuite
-- d'organisation : c'est l'historique de qui a exécuté quoi.
CREATE TABLE rmm.command_results (
    job_id uuid NOT NULL,
    machine_id uuid NOT NULL REFERENCES rmm.machines (id) ON DELETE CASCADE,
    organization_id text NOT NULL,
    status text NOT NULL CHECK (
        status IN ('pending', 'running', 'completed', 'timed_out', 'cancelled', 'failed', 'offline')
    ),
    exit_code integer,
    failure_reason text,
    started_at timestamptz,
    finished_at timestamptz,
    duration_ms bigint CHECK (duration_ms >= 0),
    stdout text NOT NULL DEFAULT '',
    stderr text NOT NULL DEFAULT '',
    output_truncated boolean NOT NULL DEFAULT false,
    PRIMARY KEY (job_id, machine_id),
    FOREIGN KEY (organization_id, job_id)
        REFERENCES rmm.command_jobs (organization_id, id) ON DELETE CASCADE
);

CREATE INDEX command_results_org_machine_idx ON rmm.command_results (organization_id, machine_id);
