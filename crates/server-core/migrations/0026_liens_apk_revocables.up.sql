-- Liens de téléchargement de l'APK (#59) : plafond de téléchargements et révocation. Un lien sert
-- au plus `max_downloads` fois (chaque téléchargement est audité, l'audit est donc borné par lien) ;
-- révoqué, il ne sert plus rien. Les liens existants gardent le plafond par défaut.
ALTER TABLE rmm.agent_download_links
    ADD COLUMN max_downloads integer NOT NULL DEFAULT 10 CHECK (max_downloads > 0),
    ADD COLUMN revoked_at timestamptz,
    ADD COLUMN revoked_by text CHECK (revoked_by <> ''),
    ADD CHECK ((revoked_at IS NULL) = (revoked_by IS NULL));

-- Purge des liens expirés (rétention) : par échéance.
CREATE INDEX agent_download_links_expires_idx ON rmm.agent_download_links (expires_at);
