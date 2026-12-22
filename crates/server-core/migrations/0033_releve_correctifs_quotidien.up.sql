-- Relevé quotidien des correctifs Windows (issue #346) : demande en cours et dernier échec, par
-- machine. La date du dernier relevé abouti existe déjà (`updates_scanned_at`, migration 0005).
--
-- - `updates_scan_requested_at`, `updates_scan_request_id` : relevé demandé par le planificateur et
--   dont la réponse n'est pas encore venue. En base, pour qu'un redémarrage du serveur ne redemande
--   pas tout le parc et pour reconnaître l'erreur qui répond à cette demande.
-- - `updates_scan_failed_at`, `updates_scan_error` : dernier échec depuis le dernier relevé abouti.
--   `updates_scan_error` est un code court (`timeout`, `agent`, ou un code Windows `0x…`), jamais le
--   texte de l'agent.
--
-- Migration NON destructive : quatre colonnes facultatives, vides, sans valeur par défaut (aucune
-- réécriture de la table). Un serveur de la version précédente les ignore.
ALTER TABLE rmm.machines
    ADD COLUMN updates_scan_requested_at timestamptz,
    ADD COLUMN updates_scan_request_id uuid,
    ADD COLUMN updates_scan_failed_at timestamptz,
    ADD COLUMN updates_scan_error text;
