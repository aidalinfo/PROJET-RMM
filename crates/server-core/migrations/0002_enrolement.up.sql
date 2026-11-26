-- Jetons d'enrôlement de groupe (S5, S11) : stockés hachés (SHA-256 d'un secret aléatoire de 256 bits),
-- durée et nombre d'usages limités, révocables.
CREATE TABLE rmm.enrollment_tokens (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    group_id uuid NOT NULL,
    token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    label text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 200),
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    max_uses integer NOT NULL CHECK (max_uses > 0),
    use_count integer NOT NULL DEFAULT 0 CHECK (use_count >= 0 AND use_count <= max_uses),
    revoked_at timestamptz,
    UNIQUE (organization_id, id),
    FOREIGN KEY (organization_id, group_id)
        REFERENCES rmm.machine_groups (organization_id, id) ON DELETE CASCADE
);

CREATE INDEX enrollment_tokens_org_idx ON rmm.enrollment_tokens (organization_id, created_at DESC);
