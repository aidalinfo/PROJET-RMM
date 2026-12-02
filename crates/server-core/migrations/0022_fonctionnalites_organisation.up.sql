-- Interrupteurs des fonctionnalités de l'organisation (ADR 0026). Tout ACTIVÉ par défaut : l'absence
-- de ligne vaut « tout activé », les organisations existantes ne perdent rien. Un interrupteur coupé
-- retire ses capacités à tous les rôles (OrgScope::can). Changés par owner et admin (capacité
-- ManageFeatures), chaque changement audité (`org_features.update`).
CREATE TABLE rmm.org_features (
    organization_id text PRIMARY KEY CHECK (organization_id <> ''),
    remote_control boolean NOT NULL DEFAULT true,
    terminal boolean NOT NULL DEFAULT true,
    scripts boolean NOT NULL DEFAULT true,
    files boolean NOT NULL DEFAULT true,
    packages boolean NOT NULL DEFAULT true,
    event_logs boolean NOT NULL DEFAULT true,
    updated_at timestamptz NOT NULL DEFAULT now(),
    updated_by text
);
