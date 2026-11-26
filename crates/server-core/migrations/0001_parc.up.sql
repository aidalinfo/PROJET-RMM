-- Parc : groupes de machines, machines, inventaire (lots 0 et 1).
-- Le schéma `rmm` est créé par le service avant les migrations (il porte la table des migrations).
-- Chaque table porte `organization_id` (C1) ; les tables filles le répètent et le lient au parent par
-- une clé étrangère composite, pour qu'une ligne ne puisse jamais pointer vers une autre organisation.

CREATE TABLE rmm.machine_groups (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    -- Consentement de l'utilisateur pour la prise en main (S9).
    consent_mode text NOT NULL DEFAULT 'prompt' CHECK (consent_mode IN ('prompt', 'notify', 'none')),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (organization_id, id),
    UNIQUE (organization_id, name)
);

CREATE TABLE rmm.machines (
    id uuid PRIMARY KEY,
    organization_id text NOT NULL CHECK (organization_id <> ''),
    group_id uuid NOT NULL,
    -- Identité de l'agent : empreinte SHA-256 de sa clé publique. Unique : un agent appartient à une
    -- et une seule organisation (C4).
    agent_id bytea NOT NULL UNIQUE CHECK (octet_length(agent_id) = 32),
    public_key bytea NOT NULL CHECK (octet_length(public_key) = 32),
    hostname text NOT NULL,
    domain text,
    os_family text CHECK (os_family IN ('windows', 'linux', 'macos')),
    os_name text,
    os_version text,
    os_build text,
    arch text CHECK (arch IN ('x86_64', 'aarch64')),
    agent_version text NOT NULL,
    status text NOT NULL DEFAULT 'offline' CHECK (status IN ('online', 'offline')),
    last_seen_at timestamptz,
    enrolled_at timestamptz NOT NULL DEFAULT now(),
    disabled_at timestamptz,
    inventory_at timestamptz,
    UNIQUE (organization_id, id),
    FOREIGN KEY (organization_id, group_id)
        REFERENCES rmm.machine_groups (organization_id, id) ON DELETE RESTRICT
);

-- Filtres de la liste des machines (P4).
CREATE INDEX machines_org_hostname_idx ON rmm.machines (organization_id, lower(hostname));
CREATE INDEX machines_org_group_idx ON rmm.machines (organization_id, group_id);
CREATE INDEX machines_org_status_idx ON rmm.machines (organization_id, status);
CREATE INDEX machines_org_os_idx ON rmm.machines (organization_id, os_family);
CREATE INDEX machines_org_last_seen_idx ON rmm.machines (organization_id, last_seen_at);

-- Dernier inventaire complet, tel que reçu (§4.3 mécanisme 12 : le JSON pour la charge variable).
-- Il suit la machine si elle change d'organisation (ON UPDATE CASCADE).
CREATE TABLE rmm.machine_inventories (
    machine_id uuid PRIMARY KEY,
    organization_id text NOT NULL,
    collected_at timestamptz NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now(),
    snapshot jsonb NOT NULL,
    FOREIGN KEY (organization_id, machine_id)
        REFERENCES rmm.machines (organization_id, id) ON UPDATE CASCADE ON DELETE CASCADE
);

-- Logiciels installés, interrogeables : « quels postes de ce client ont telle version de tel
-- logiciel » (§4.3 mécanisme 12).
CREATE TABLE rmm.machine_software (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id text NOT NULL,
    machine_id uuid NOT NULL,
    name text NOT NULL,
    version text,
    publisher text,
    install_date text,
    FOREIGN KEY (organization_id, machine_id)
        REFERENCES rmm.machines (organization_id, id) ON UPDATE CASCADE ON DELETE CASCADE
);

CREATE INDEX machine_software_org_name_idx ON rmm.machine_software (organization_id, lower(name), version);
CREATE INDEX machine_software_machine_idx ON rmm.machine_software (machine_id);
