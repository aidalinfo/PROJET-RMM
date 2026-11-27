-- Journal d'audit de l'INSTANCE (S8) : actions de compte et d'instance, hors de toute organisation
-- (connexion, double authentification, mot de passe, administration des utilisateurs, refus d'un
-- webhook non attribué…). `rmm.audit_log` garde `organization_id NOT NULL` : le journal d'une
-- organisation reste cloisonné (C5) et ne peut pas recevoir une ligne sans organisation. Lecture
-- réservée à l'administrateur de l'instance (ADR 0011).
CREATE TABLE rmm.instance_audit_log (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    actor_kind text NOT NULL CHECK (actor_kind IN ('user', 'system', 'agent')),
    actor_id text NOT NULL,
    action text NOT NULL,
    target_kind text,
    target_id text,
    outcome text NOT NULL CHECK (outcome IN ('success', 'failure', 'denied')),
    source_ip inet,
    details jsonb NOT NULL DEFAULT '{}'::jsonb
);

CREATE INDEX instance_audit_log_time_idx ON rmm.instance_audit_log (occurred_at DESC, id DESC);

-- Ajout seul, comme `rmm.audit_log` (même fonction) : seule la purge de rétention supprime.
CREATE TRIGGER instance_audit_log_no_update
    BEFORE UPDATE ON rmm.instance_audit_log
    FOR EACH ROW EXECUTE FUNCTION rmm.audit_log_append_only();
