-- Paramètres des scripts (#97, ADR 0029), passés à l'interpréteur en variables d'environnement.
--
-- - `scripts.parameters` : paramètres déclarés par la bibliothèque, `[{name, description, default?,
--   secret}]`. Un paramètre secret n'a pas de valeur par défaut : elle serait conservée en clair.
-- - `command_jobs.parameters` : paramètres d'un ordre, `[{name, value?, secret}]`. La valeur d'un
--   secret n'est JAMAIS conservée : seul son nom l'est (elle ne vit qu'en mémoire, le temps de
--   l'envoi aux agents).
-- - `ai_action_request.parameters` : paramètres figés d'une proposition d'agent IA (jamais secrets).
ALTER TABLE rmm.scripts
    ADD COLUMN parameters jsonb NOT NULL DEFAULT '[]'::jsonb
        CHECK (jsonb_typeof(parameters) = 'array')
        CHECK (NOT jsonb_path_exists(parameters, '$[*] ? (@.secret == true && exists(@.default))'));

ALTER TABLE rmm.command_jobs
    ADD COLUMN parameters jsonb NOT NULL DEFAULT '[]'::jsonb
        CHECK (jsonb_typeof(parameters) = 'array')
        CHECK (NOT jsonb_path_exists(parameters, '$[*] ? (@.secret == true && exists(@.value))'));

ALTER TABLE rmm.ai_action_request
    ADD COLUMN parameters jsonb NOT NULL DEFAULT '[]'::jsonb
        CHECK (jsonb_typeof(parameters) = 'array')
        CHECK (NOT jsonb_path_exists(parameters, '$[*] ? (@.secret == true)'));
