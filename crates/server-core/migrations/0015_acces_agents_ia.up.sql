-- Accès des agents IA (serveur MCP, ADR 0018), par organisation. Désactivé par défaut : l'absence de
-- ligne vaut « désactivé ». Seuls owner et admin le changent (capacité ManageAiAccess), chaque
-- changement est audité (`ai_access.update`).
--
-- Contrat avec la console, qui lit aussi cette table à l'émission des jetons MCP (revendication
-- `orgs`) : nom de table et colonnes figés. La colonne d'organisation s'appelle donc `org_id` et non
-- `organization_id` ; le méta-test C3 reconnaît les deux noms (Database::organization_scoped_tables).
CREATE TABLE rmm.org_ai_access (
    org_id text PRIMARY KEY CHECK (org_id <> ''),
    enabled boolean NOT NULL DEFAULT false,
    updated_at timestamptz NOT NULL DEFAULT now(),
    updated_by text
);
