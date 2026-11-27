-- Lot 5 : dépôt de paquets, fenêtres de maintenance, déploiements planifiés, correctifs Windows en
-- attente (CDC §6.2, §4.3 mécanismes 8, 10, 11 ; ADR 0005).
-- Chaque table porte `organization_id` (C1) et se lie à ses parents par des clés étrangères
-- composites, comme 0001 : une ligne ne peut jamais pointer vers une autre organisation.

-- Paquet logique. Le retrait est une suppression LOGIQUE (`retired_at`) : l'historique des
-- déploiements garde ses références (lot 5 critère 6).
CREATE TABLE rmm.packages (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    description text NOT NULL DEFAULT '' CHECK (char_length(description) <= 2000),
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    retired_at timestamptz,
    UNIQUE (organization_id, id)
);

-- Un nom n'est réservé que par un paquet encore au dépôt.
CREATE UNIQUE INDEX packages_org_name_active_idx
    ON rmm.packages (organization_id, lower(name)) WHERE retired_at IS NULL;

-- Version installable. MSI et EXE : fichier stocké HORS base, sur disque, adressé par son SHA-256
-- (taille et empreinte enregistrées ici, vérifiées par l'agent avant exécution, mécanisme 8).
-- winget : identifiant exact du paquet (ADR 0005), pas de fichier.
CREATE TABLE rmm.package_versions (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    package_id uuid NOT NULL,
    version text NOT NULL CHECK (char_length(version) BETWEEN 1 AND 100),
    kind text NOT NULL CHECK (kind IN ('msi', 'exe', 'winget')),
    install_args text[] NOT NULL DEFAULT '{}',
    success_exit_codes integer[] NOT NULL DEFAULT '{0,3010}',
    timeout_secs integer NOT NULL CHECK (timeout_secs > 0),
    winget_id text CHECK (winget_id IS NULL OR char_length(winget_id) BETWEEN 1 AND 200),
    winget_version text CHECK (winget_version IS NULL OR char_length(winget_version) BETWEEN 1 AND 100),
    file_name text CHECK (file_name IS NULL OR char_length(file_name) BETWEEN 1 AND 255),
    sha256 bytea CHECK (sha256 IS NULL OR octet_length(sha256) = 32),
    size_bytes bigint CHECK (size_bytes IS NULL OR size_bytes > 0),
    uploaded_at timestamptz,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    retired_at timestamptz,
    UNIQUE (organization_id, id),
    UNIQUE (organization_id, package_id, version),
    FOREIGN KEY (organization_id, package_id)
        REFERENCES rmm.packages (organization_id, id) ON DELETE RESTRICT,
    CHECK ((kind = 'winget') = (winget_id IS NOT NULL)),
    CHECK (kind <> 'winget' OR (sha256 IS NULL AND size_bytes IS NULL AND file_name IS NULL)),
    -- Le fichier se dépose en une fois : empreinte, taille, nom et date vont ensemble.
    CHECK ((sha256 IS NULL) = (size_bytes IS NULL) AND (sha256 IS NULL) = (uploaded_at IS NULL)
           AND (sha256 IS NULL) = (file_name IS NULL))
);

CREATE INDEX package_versions_org_package_idx ON rmm.package_versions (organization_id, package_id);
CREATE INDEX package_versions_sha256_idx ON rmm.package_versions (sha256) WHERE sha256 IS NOT NULL;

-- Fenêtre de maintenance hebdomadaire, dans un fuseau horaire IANA EXPLICITE (« 22 h » n'a de sens
-- que dans un fuseau). Jours : masque, bit 0 = lundi … bit 6 = dimanche. Une fenêtre peut passer
-- minuit (début 22 h, durée 4 h).
CREATE TABLE rmm.maintenance_windows (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    timezone text NOT NULL CHECK (char_length(timezone) BETWEEN 1 AND 100),
    days_mask smallint NOT NULL CHECK (days_mask BETWEEN 1 AND 127),
    start_minute integer NOT NULL CHECK (start_minute BETWEEN 0 AND 1439),
    duration_minutes integer NOT NULL CHECK (duration_minutes BETWEEN 1 AND 1440),
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (organization_id, id),
    UNIQUE (organization_id, name)
);

-- Déploiement : un paquet (version) ou une liste de correctifs Windows, sur des machines figées à la
-- création (sélection ou groupe). Nom, version et empreinte du paquet sont recopiés : l'historique
-- reste lisible même après le retrait du paquet (critère 6).
CREATE TABLE rmm.deployments (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    kind text NOT NULL CHECK (kind IN ('package', 'windows_updates')),
    package_version_id uuid,
    package_name text,
    package_version text,
    package_kind text CHECK (package_kind IS NULL OR package_kind IN ('msi', 'exe', 'winget')),
    package_sha256 bytea CHECK (package_sha256 IS NULL OR octet_length(package_sha256) = 32),
    update_ids text[] NOT NULL DEFAULT '{}',
    -- Provenance seulement : les machines visées sont dans deployment_targets.
    target_group_id uuid,
    maintenance_window_id uuid,
    start_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    max_concurrency integer NOT NULL CHECK (max_concurrency BETWEEN 1 AND 1000),
    max_attempts integer NOT NULL CHECK (max_attempts BETWEEN 1 AND 10),
    timeout_secs integer NOT NULL CHECK (timeout_secs > 0),
    status text NOT NULL DEFAULT 'scheduled'
        CHECK (status IN ('scheduled', 'running', 'completed', 'cancelled')),
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz,
    cancelled_at timestamptz,
    UNIQUE (organization_id, id),
    CHECK (expires_at > start_at),
    CHECK ((kind = 'package') = (package_version_id IS NOT NULL)),
    CHECK (kind = 'package' OR (package_name IS NULL AND package_sha256 IS NULL)),
    FOREIGN KEY (organization_id, package_version_id)
        REFERENCES rmm.package_versions (organization_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (organization_id, maintenance_window_id)
        REFERENCES rmm.maintenance_windows (organization_id, id) ON DELETE RESTRICT
);

CREATE INDEX deployments_org_created_idx ON rmm.deployments (organization_id, created_at DESC);
-- Le planificateur ne parcourt que les déploiements actifs.
CREATE INDEX deployments_active_idx ON rmm.deployments (status)
    WHERE status IN ('scheduled', 'running');

-- État par machine. Le jeton de téléchargement (agents, plan agent) est stocké haché, lié à cette
-- ligne (déploiement × machine), et effacé dès que la cible quitte l'état `running`.
CREATE TABLE rmm.deployment_targets (
    deployment_id uuid NOT NULL,
    machine_id uuid NOT NULL REFERENCES rmm.machines (id) ON DELETE CASCADE,
    organization_id text NOT NULL,
    status text NOT NULL DEFAULT 'pending' CHECK (
        status IN ('pending', 'running', 'succeeded', 'succeeded_reboot_required', 'failed',
                   'offline', 'cancelled')
    ),
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    stage text CHECK (stage IS NULL OR stage IN ('downloading', 'verifying', 'installing')),
    exit_code integer,
    failure_reason text,
    log_tail text NOT NULL DEFAULT '',
    update_results jsonb,
    dispatched_at timestamptz,
    deadline_at timestamptz,
    started_at timestamptz,
    finished_at timestamptz,
    download_token_hash bytea UNIQUE
        CHECK (download_token_hash IS NULL OR octet_length(download_token_hash) = 32),
    download_token_expires_at timestamptz,
    PRIMARY KEY (deployment_id, machine_id),
    FOREIGN KEY (organization_id, deployment_id)
        REFERENCES rmm.deployments (organization_id, id) ON DELETE CASCADE,
    CHECK ((download_token_hash IS NULL) = (download_token_expires_at IS NULL)),
    CHECK (status = 'running' OR download_token_hash IS NULL)
);

CREATE INDEX deployment_targets_org_machine_idx ON rmm.deployment_targets (organization_id, machine_id);
CREATE INDEX deployment_targets_running_idx ON rmm.deployment_targets (deployment_id)
    WHERE status = 'running';

-- Journal d'exécution du planificateur (mécanisme 11) : démarrage, envoi, résultat, relance,
-- échéance, par déploiement et par machine.
CREATE TABLE rmm.deployment_events (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id text NOT NULL,
    deployment_id uuid NOT NULL,
    machine_id uuid,
    occurred_at timestamptz NOT NULL,
    kind text NOT NULL,
    message text NOT NULL DEFAULT '',
    FOREIGN KEY (organization_id, deployment_id)
        REFERENCES rmm.deployments (organization_id, id) ON DELETE CASCADE
);

CREATE INDEX deployment_events_deployment_idx ON rmm.deployment_events (deployment_id, id);

-- Correctifs Windows en attente, par machine : dernier relevé (`ListWindowsUpdates`). La date du
-- relevé est sur la machine : un relevé vide (« rien en attente ») se distingue de « jamais relevé ».
ALTER TABLE rmm.machines ADD COLUMN updates_scanned_at timestamptz;

CREATE TABLE rmm.machine_pending_updates (
    machine_id uuid NOT NULL,
    organization_id text NOT NULL,
    update_id text NOT NULL CHECK (char_length(update_id) BETWEEN 1 AND 200),
    revision integer NOT NULL,
    title text NOT NULL,
    kb_article_ids text[] NOT NULL DEFAULT '{}',
    classification text,
    severity text,
    size_bytes bigint,
    is_downloaded boolean NOT NULL,
    reboot_required boolean NOT NULL,
    collected_at timestamptz NOT NULL,
    PRIMARY KEY (machine_id, update_id),
    FOREIGN KEY (organization_id, machine_id)
        REFERENCES rmm.machines (organization_id, id) ON UPDATE CASCADE ON DELETE CASCADE
);

CREATE INDEX machine_pending_updates_org_idx ON rmm.machine_pending_updates (organization_id, machine_id);
