-- Demandes d'aide de l'utilisateur d'un poste (lot 13, ADR 0020) : l'utilisateur du téléphone touche
-- « Demander de l'aide » (accueil) ou « Pas encore » (fin de session) ; la console la montre sur la
-- fiche et dans la liste des appareils. Un signal, pas un ticket (CDC N-objectifs) : une demande est
-- ouverte, puis close par un technicien depuis la console ou par l'ouverture d'une prise en main.
CREATE TABLE rmm.machine_help_requests (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    -- Pas de clé étrangère : la demande survit au retrait de la machine, comme le journal.
    machine_id uuid NOT NULL,
    -- Date de réception par le serveur (l'horloge du téléphone n'est pas fiable).
    requested_at timestamptz NOT NULL DEFAULT now(),
    origin text NOT NULL CHECK (origin IN ('home', 'session_end', 'other')),
    -- Texte libre de l'utilisateur, validé par le serveur (500 octets au plus).
    message text CHECK (message IS NULL OR octet_length(message) BETWEEN 1 AND 500),
    closed_at timestamptz,
    -- Utilisateur de la console qui l'a close, directement ou en ouvrant une prise en main (NULL : machine
    -- retirée ou transférée, ou demande ouverte).
    closed_by text,
    close_reason text CHECK (close_reason IN ('operator', 'session', 'machine_removed')),
    CHECK ((closed_at IS NULL) = (close_reason IS NULL))
);

-- Anti-rafale : une seule demande ouverte par machine ; une répétition pendant qu'elle l'est ne
-- crée rien.
CREATE UNIQUE INDEX machine_help_requests_open_idx
    ON rmm.machine_help_requests (organization_id, machine_id) WHERE closed_at IS NULL;
CREATE INDEX machine_help_requests_machine_idx
    ON rmm.machine_help_requests (organization_id, machine_id, requested_at DESC);
