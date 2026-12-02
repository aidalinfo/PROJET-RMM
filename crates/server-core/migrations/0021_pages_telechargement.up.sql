-- Page publique de téléchargement de l'agent Android, une par organisation (ADR 0027) : un lien
-- permanent `/d/<identifiant>` que l'organisation donne aux utilisateurs de ses téléphones, protégé
-- ou non par un mot de passe. La page ne sert que l'APK courant (par un lien à durée limitée de
-- `agent_download_links`), jamais un jeton d'enrôlement.
--
-- - `slug` : identifiant du lien, 192 bits aléatoires en base64url, gardé EN CLAIR (l'administrateur
--   doit pouvoir réafficher le lien) ; « régénérer » le remplace, l'ancien meurt aussitôt.
-- - `password_hash` : schéma de Better Auth (`<sel hex>:<scrypt hex>`), jamais le mot de passe.
-- - `attempts` / `attempts_window_start` : essais de mot de passe réservés dans la fenêtre courante
--   (limitation des essais, comptés AVANT le calcul scrypt) ; remis à zéro par un essai réussi.
CREATE TABLE rmm.agent_download_pages (
    organization_id text PRIMARY KEY CHECK (organization_id <> ''),
    slug text NOT NULL UNIQUE CHECK (slug ~ '^[A-Za-z0-9_-]{32}$'),
    enabled boolean NOT NULL DEFAULT false,
    password_hash text CHECK (password_hash IS NULL OR password_hash ~ '^[0-9a-f]{32}:[0-9a-f]{128}$'),
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    attempts_window_start timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    updated_by text NOT NULL CHECK (updated_by <> '')
);
