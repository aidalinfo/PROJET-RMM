-- Relevé quotidien des appareils facturables (ADR 0035 § 5, lot L2 ; issue #109).
--
-- Une ligne par organisation et par jour (UTC), écrite par le planificateur de rmm-server en mode
-- hébergé seulement (`RMM_HOSTING_MODE=hosted`), pour les seules organisations qui ont une ligne dans
-- `organization_billing`. La clé primaire rend le relevé rejouable : le premier relevé du jour reste.
--
-- Clé étrangère sans cascade : l'usage relevé ne disparaît jamais comme effet de bord. Seule la
-- suppression à l'échéance d'une fin de contrat (ADR 0034) retire les deux, usage d'abord.
--
-- Migration NON destructive : une table ajoutée, vide.
CREATE TABLE rmm.device_usage_daily (
    organization_id text NOT NULL REFERENCES rmm.organization_billing (organization_id),
    day date NOT NULL,
    devices integer NOT NULL CHECK (devices >= 0),
    -- Répartition par système : {"windows": 12, "android": 3}. Leur somme vaut `devices`.
    by_os jsonb NOT NULL CHECK (jsonb_typeof(by_os) = 'object'),
    recorded_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, day)
);
