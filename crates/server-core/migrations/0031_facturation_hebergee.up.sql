-- État de facturation d'une organisation hébergée (ADR 0035 § 5, lot L1).
--
-- Table passerelle : l'abonnement vit dans le schéma `auth`, que rmm-server ne lit pas (ADR 0031). La
-- console y écrira l'état (lots suivants). Absence de ligne = organisation hors facturation : c'est le
-- cas de toute instance auto-hébergée, de l'organisation interne et des organisations existantes.
--
-- AUCUN code n'autorise ni ne refuse une action d'après cette table : rmm-server n'en lit que
-- l'existence de la ligne, pour savoir quelles organisations entrent dans le relevé des appareils.
-- `status` ne porte que des faits de facturation. Les états qui restreindraient l'usage dépendent de
-- décisions non prises (ADR 0035 § 9, Q1 et Q2) : ils ne sont pas créés ici, l'échéance d'essai non plus.
--
-- Migration NON destructive : une table ajoutée, vide, aucune donnée existante lue ni modifiée.
CREATE TABLE rmm.organization_billing (
    organization_id text PRIMARY KEY CHECK (organization_id <> ''),
    status text NOT NULL CHECK (status IN ('trial', 'active', 'past_due')),
    status_since timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now(),
    -- Utilisateur de la console (identifiant) ou acteur système (`system:stripe`…) : jamais un courriel.
    updated_by text NOT NULL CHECK (updated_by <> '')
);
