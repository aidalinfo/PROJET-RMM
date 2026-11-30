-- Enregistrement du contenu des sessions terminal (ADR 0024) : ce qui s'affiche (sortie de l'agent),
-- ce qui est tapé (entrées des spectateurs, avec leur auteur) et les redimensionnements, horodatés en
-- millisecondes depuis l'ouverture. Le relais écrit par lots, depuis une tâche à part : la session
-- n'attend jamais la base.

-- Réglage par organisation, ACTIVÉ par défaut : l'absence de ligne vaut « activé ». Changé par owner
-- et admin (capacité ManageTerminalRecording), chaque changement audité (`terminal_recording.update`).
CREATE TABLE rmm.org_terminal_recording (
    organization_id text PRIMARY KEY CHECK (organization_id <> ''),
    enabled boolean NOT NULL DEFAULT true,
    updated_at timestamptz NOT NULL DEFAULT now(),
    updated_by text
);

-- Un enregistrement par session terminal ; son identifiant est celui de la session du relais.
CREATE TABLE rmm.terminal_recordings (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    -- Pas de clé étrangère : l'enregistrement survit au retrait de la machine, comme le journal.
    machine_id uuid NOT NULL,
    -- Utilisateur qui a ouvert la session.
    opened_by text NOT NULL CHECK (opened_by <> ''),
    opened_at timestamptz NOT NULL,
    closed_at timestamptz,
    shell text NOT NULL CHECK (shell IN ('powershell', 'cmd', 'sh', 'bash')),
    context text NOT NULL CHECK (context IN ('system', 'logged_on_user')),
    cols integer NOT NULL CHECK (cols > 0),
    rows integer NOT NULL CHECK (rows > 0),
    -- Octets bruts enregistrés (sortie du terminal, entrées des spectateurs).
    bytes_out bigint NOT NULL DEFAULT 0 CHECK (bytes_out >= 0),
    bytes_in bigint NOT NULL DEFAULT 0 CHECK (bytes_in >= 0),
    -- Vrai si une partie du contenu manque : plafond de sortie atteint, file ou base saturée.
    truncated boolean NOT NULL DEFAULT false,
    UNIQUE (organization_id, id)
);

CREATE INDEX terminal_recordings_org_opened_idx
    ON rmm.terminal_recordings (organization_id, opened_at DESC, id DESC);
CREATE INDEX terminal_recordings_opened_idx ON rmm.terminal_recordings (opened_at);

-- Lots d'événements encodés (lignes JSON, voir ADR 0024), dans l'ordre de `seq`. Ajout seul : un lot
-- écrit ne se modifie pas ; seules la purge de rétention et la suppression de l'enregistrement
-- suppriment.
CREATE TABLE rmm.terminal_recording_chunks (
    recording_id uuid NOT NULL,
    seq integer NOT NULL CHECK (seq >= 0),
    organization_id text NOT NULL CHECK (organization_id <> ''),
    data bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (recording_id, seq),
    FOREIGN KEY (organization_id, recording_id)
        REFERENCES rmm.terminal_recordings (organization_id, id) ON DELETE CASCADE
);

CREATE TRIGGER terminal_recording_chunks_no_update
    BEFORE UPDATE ON rmm.terminal_recording_chunks
    FOR EACH ROW EXECUTE FUNCTION rmm.audit_log_append_only();
