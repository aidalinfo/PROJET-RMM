-- Liens de téléchargement de l'APK Android sans compte (lot 13, ADR 0020) : le téléphone n'a ni
-- session de la console ni agent quand il télécharge l'application. La console crée un lien à durée
-- limitée pour une version Android publiée ; le jeton est aléatoire (256 bits), seule son empreinte
-- SHA-256 est gardée. Le lien appartient à l'organisation qui l'a créé : chaque téléchargement est
-- journalisé dans son audit.
CREATE TABLE rmm.agent_download_links (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    release_id uuid NOT NULL REFERENCES rmm.agent_releases (id),
    token_hash bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    created_by text NOT NULL CHECK (created_by <> ''),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    download_count integer NOT NULL DEFAULT 0 CHECK (download_count >= 0),
    CHECK (expires_at > created_at)
);

CREATE INDEX agent_download_links_org_idx
    ON rmm.agent_download_links (organization_id, created_at DESC);
CREATE INDEX agent_download_links_release_idx ON rmm.agent_download_links (release_id);
