-- Listes d'IP du plan opérateur, par organisation (S14, §7.6, R11).
CREATE TABLE rmm.ip_allowlist_entries (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    cidr cidr NOT NULL,
    label text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 200),
    -- Facultative : une entrée expirée ne compte plus (R11, contre-mesure 3).
    expires_at timestamptz,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (organization_id, id),
    UNIQUE (organization_id, cidr)
);

-- Journal d'audit (S8, C5). Ajout seul : une ligne ne se modifie pas ; seule la purge de rétention
-- supprime.
CREATE TABLE rmm.audit_log (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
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

CREATE INDEX audit_log_org_time_idx ON rmm.audit_log (organization_id, occurred_at DESC, id DESC);
CREATE INDEX audit_log_time_idx ON rmm.audit_log (occurred_at);

CREATE FUNCTION rmm.audit_log_append_only() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'le journal d''audit ne se modifie pas';
END;
$$;

CREATE TRIGGER audit_log_no_update
    BEFORE UPDATE ON rmm.audit_log
    FOR EACH ROW EXECUTE FUNCTION rmm.audit_log_append_only();
