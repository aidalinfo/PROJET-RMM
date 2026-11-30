-- Actions des agents IA (serveur MCP v2) : l'agent PROPOSE une exécution, un humain la VALIDE dans
-- la console, puis seulement le RMM l'exécute par le chemin existant des commandes.
-- Spec : docs/superpowers/specs/2026-11-30-mcp-v2-actions-design.md ; ADR 0022.

-- Réglages par organisation, emboîtés : bureau (lot B) → actions → lecture. Désactivés par défaut.
-- Colonnes ajoutées à la table du contrat avec la console (migration 0015), qui ne lit que `enabled`.
ALTER TABLE rmm.org_ai_access
    ADD COLUMN actions_enabled boolean NOT NULL DEFAULT false,
    ADD COLUMN desktop_enabled boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT org_ai_access_actions_need_read CHECK (NOT actions_enabled OR enabled),
    ADD CONSTRAINT org_ai_access_desktop_needs_actions CHECK (NOT desktop_enabled OR actions_enabled);

-- Demande d'action proposée par un agent IA. Ce qui est validé est EXACTEMENT ce qui est stocké :
-- script figé (texte et empreinte) et machines résolues à la proposition.
CREATE TABLE rmm.ai_action_request (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    -- Utilisateur pour qui l'agent agit (`sub` du jeton MCP) : lui seul valide.
    requested_by text NOT NULL CHECK (requested_by <> ''),
    -- Client OAuth du jeton (`azp`).
    client_id text NOT NULL,
    kind text NOT NULL CHECK (kind IN ('execution', 'desktop_session')),
    -- Justification écrite par l'agent : une donnée, jamais une consigne.
    reason text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 2000),
    shell text CHECK (shell IN ('powershell', 'cmd', 'sh', 'bash')),
    context text CHECK (context IN ('system', 'logged_on_user')),
    timeout_secs integer CHECK (timeout_secs > 0),
    -- Provenance seulement : le texte exécuté est `script_body`.
    script_id uuid,
    script_body text,
    script_sha256 text,
    machine_ids uuid[] NOT NULL CHECK (cardinality(machine_ids) BETWEEN 1 AND 50),
    -- Session de dépannage visuel (lot B).
    duration_minutes integer CHECK (duration_minutes BETWEEN 5 AND 30),
    session_closed_at timestamptz,
    status text NOT NULL DEFAULT 'pending' CHECK (
        status IN ('pending', 'approving', 'approved', 'refused', 'expired', 'cancelled')
    ),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    decided_by text,
    decided_at timestamptz,
    decision_note text CHECK (char_length(decision_note) <= 500),
    -- Exécution créée à la validation (même organisation, `rmm.command_jobs`).
    execution_id uuid,
    UNIQUE (organization_id, id),
    CHECK (kind <> 'execution' OR (shell IS NOT NULL AND context IS NOT NULL
        AND timeout_secs IS NOT NULL AND script_body IS NOT NULL AND script_sha256 IS NOT NULL))
);

CREATE INDEX ai_action_request_org_created_idx
    ON rmm.ai_action_request (organization_id, created_at DESC);
CREATE INDEX ai_action_request_pending_idx
    ON rmm.ai_action_request (organization_id, requested_by) WHERE status = 'pending';

-- Origine d'une exécution : la demande d'agent IA validée dont elle est issue (absente pour une
-- exécution lancée depuis la console).
ALTER TABLE rmm.command_jobs ADD COLUMN ai_action_request_id uuid;
