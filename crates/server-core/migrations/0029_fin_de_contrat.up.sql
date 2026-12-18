-- Fin de contrat d'une organisation et suppression de ses données à l'échéance (issue #234).
--
-- Une ligne par organisation résiliée : posée par l'opérateur de l'instance depuis la console (CLI
-- d'administration), retirée s'il annule avant l'échéance. Tant qu'elle existe, l'organisation est
-- fermée à ses membres (console et API). À `purge_due_at` (fin de contrat + 30 jours par défaut,
-- `RMM_CONTRACT_PURGE_DAYS`), le planificateur de rmm-server supprime ses données du parc
-- (`data_purged_at`), puis la console son organisation, ses membres et les comptes qui n'appartiennent
-- à aucune autre organisation (`accounts_purged_at`). Chaque étape est reprise au passage suivant
-- tant que son marqueur est vide.
--
-- La ligne reste après la suppression : elle ne porte que des identifiants et, détaché de
-- l'organisation supprimée, son identifiant client Stripe (`stripe_customer_id`). Les données de
-- facturation (`subscription`, `billingEvent`) et les preuves de contrat ne sont jamais purgées.
--
-- Migration NON destructive : une table ajoutée, aucune donnée existante lue ni modifiée.
CREATE TABLE rmm.organization_contracts (
    organization_id text PRIMARY KEY CHECK (organization_id <> ''),
    ended_at timestamptz NOT NULL DEFAULT now(),
    -- Utilisateur de la console (identifiant) ou `system:cli` : jamais un courriel.
    ended_by text NOT NULL CHECK (ended_by <> ''),
    purge_due_at timestamptz NOT NULL,
    data_purged_at timestamptz,
    accounts_purged_at timestamptz,
    stripe_customer_id text,
    CHECK (purge_due_at >= ended_at),
    CHECK (accounts_purged_at IS NULL OR data_purged_at IS NOT NULL)
);

CREATE INDEX organization_contracts_due_idx ON rmm.organization_contracts (purge_due_at)
    WHERE data_purged_at IS NULL;
