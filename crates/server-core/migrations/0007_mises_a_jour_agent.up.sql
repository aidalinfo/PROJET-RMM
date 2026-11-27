-- Auto-mise à jour des agents (CDC §4.3 mécanisme 7, S6, annexe C.5 ; ADR 0007) : versions d'agent
-- publiées, campagnes de mise à jour par organisation, état par machine.

-- Versions publiées : catalogue de l'INSTANCE, sans organisation. Un binaire d'agent est le même
-- pour toutes les organisations ; seul l'administrateur de l'instance le publie (route réservée).
-- Le fichier est dans le dépôt des binaires (adressé par son SHA-256, comme les paquets du lot 5).
-- Seule table du schéma sans `organization_id` : exception déclarée dans le test C3 (méta).
CREATE TABLE rmm.agent_releases (
    id uuid PRIMARY KEY,
    version text NOT NULL CHECK (version ~ '^[0-9A-Za-z][0-9A-Za-z.+_-]{0,63}$'),
    os_family text NOT NULL CHECK (os_family IN ('windows', 'linux', 'macos')),
    arch text NOT NULL CHECK (arch IN ('x86_64', 'aarch64')),
    file_name text NOT NULL CHECK (char_length(file_name) BETWEEN 1 AND 255),
    sha256 bytea NOT NULL CHECK (octet_length(sha256) = 32),
    size_bytes bigint NOT NULL CHECK (size_bytes > 0),
    notes text NOT NULL DEFAULT '' CHECK (char_length(notes) <= 2000),
    published_by text NOT NULL,
    published_at timestamptz NOT NULL DEFAULT now(),
    retired_at timestamptz
);

-- Une version × système × architecture n'est publiée qu'une fois tant qu'elle n'est pas retirée.
CREATE UNIQUE INDEX agent_releases_active_idx
    ON rmm.agent_releases (version, os_family, arch) WHERE retired_at IS NULL;
CREATE INDEX agent_releases_sha256_idx ON rmm.agent_releases (sha256);

-- Campagne : une version cible, sur des machines figées à la création (sélection ou groupe),
-- déployée par lots. Arrêt automatique (`stopped`) si la part de refus et de retours arrière parmi
-- les machines terminées dépasse le seuil.
CREATE TABLE rmm.agent_update_campaigns (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    version text NOT NULL CHECK (char_length(version) BETWEEN 1 AND 64),
    -- Provenance seulement : les machines visées sont dans agent_update_targets.
    target_group_id uuid,
    batch_size integer NOT NULL CHECK (batch_size BETWEEN 1 AND 1000),
    failure_threshold_percent integer NOT NULL CHECK (failure_threshold_percent BETWEEN 0 AND 100),
    rollback_after_secs integer NOT NULL CHECK (rollback_after_secs BETWEEN 30 AND 3600),
    status text NOT NULL DEFAULT 'running'
        CHECK (status IN ('running', 'stopped', 'completed', 'cancelled')),
    stop_reason text,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz,
    UNIQUE (organization_id, id),
    CHECK ((status = 'running') = (finished_at IS NULL))
);

CREATE INDEX agent_update_campaigns_org_created_idx
    ON rmm.agent_update_campaigns (organization_id, created_at DESC);
CREATE INDEX agent_update_campaigns_running_idx
    ON rmm.agent_update_campaigns (status) WHERE status = 'running';

-- État par machine. `release_id` : binaire retenu pour le système et l'architecture de la machine
-- (NULL si aucun n'est publié : la cible est `unsupported`). Le jeton de téléchargement est stocké
-- haché, lié à cette ligne, effacé dès que la cible quitte l'envoi en cours.
CREATE TABLE rmm.agent_update_targets (
    campaign_id uuid NOT NULL,
    machine_id uuid NOT NULL,
    organization_id text NOT NULL,
    release_id uuid REFERENCES rmm.agent_releases (id) ON DELETE RESTRICT,
    from_version text,
    status text NOT NULL DEFAULT 'pending' CHECK (
        status IN ('pending', 'sent', 'downloading', 'verified', 'succeeded', 'rejected',
                   'rolled_back', 'unsupported', 'failed', 'skipped', 'cancelled')
    ),
    reason text CHECK (reason IS NULL OR char_length(reason) <= 1000),
    dispatched_at timestamptz,
    updated_at timestamptz,
    finished_at timestamptz,
    download_token_hash bytea UNIQUE
        CHECK (download_token_hash IS NULL OR octet_length(download_token_hash) = 32),
    download_token_expires_at timestamptz,
    PRIMARY KEY (campaign_id, machine_id),
    FOREIGN KEY (organization_id, campaign_id)
        REFERENCES rmm.agent_update_campaigns (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, machine_id)
        REFERENCES rmm.machines (organization_id, id) ON UPDATE CASCADE ON DELETE CASCADE,
    CHECK ((download_token_hash IS NULL) = (download_token_expires_at IS NULL)),
    CHECK (status IN ('sent', 'downloading', 'verified') OR download_token_hash IS NULL)
);

CREATE INDEX agent_update_targets_org_machine_idx
    ON rmm.agent_update_targets (organization_id, machine_id);
CREATE INDEX agent_update_targets_inflight_idx ON rmm.agent_update_targets (campaign_id)
    WHERE status IN ('sent', 'downloading', 'verified');
