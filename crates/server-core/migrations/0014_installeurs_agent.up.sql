-- Installeurs de l'agent téléchargeables depuis la console (ADR 0015). Le catalogue des versions
-- publiées (0007) distingue désormais le type de fichier :
--   - `binary` : le binaire nu (`rmm-agent.exe`, `rmm-agent`), celui de l'auto-mise à jour. C'est
--     aussi l'installeur sous Windows et macOS (`rmm-agent install` se copie lui-même) ;
--   - `deb`, `rpm` : paquets Linux (le binaire seul ne suffit pas : l'unité systemd et les
--     répertoires viennent du paquet). Jamais choisis par une campagne de mise à jour.
-- Toujours une table de l'instance, sans organisation (exception C3 inchangée).
ALTER TABLE rmm.agent_releases
    ADD COLUMN kind text NOT NULL DEFAULT 'binary' CHECK (kind IN ('binary', 'deb', 'rpm')),
    ADD CONSTRAINT agent_releases_kind_os_check CHECK (kind = 'binary' OR os_family = 'linux');

-- Une version × système × architecture × type n'est publiée qu'une fois tant qu'elle n'est pas retirée.
DROP INDEX rmm.agent_releases_active_idx;
CREATE UNIQUE INDEX agent_releases_active_idx
    ON rmm.agent_releases (version, os_family, arch, kind) WHERE retired_at IS NULL;
