-- Rôles PostgreSQL de l'instance (issue #22, ADR 0030). Lancé en SUPERUTILISATEUR par le service
-- `db-roles` de docker-compose.yml à chaque `docker compose up`, avant rmm-server et la console :
-- idempotent, il crée ce qui manque et remet les propriétés en ordre (installation existante, base
-- restaurée par `pg_restore --no-owner --role=rmm`).
--
--   rmm_data    NOLOGIN. Propriétaire du schéma `rmm` et de tout ce qu'il contient.
--   rmm         LOGIN, la console. Propriétaire de la base et du schéma `auth` (Better Auth, ADR 0013) ;
--               membre de rmm_data : elle lit et écrit les tables du parc (audit, liste d'IP…).
--   rmm_server  LOGIN, rmm-server. Membre de rmm_data seulement, et chaque session agit EN rmm_data
--               (`ALTER ROLE … SET role`) : ce que ses migrations créent appartient à rmm_data, donc
--               reste accessible à la console. AUCUN droit sur le schéma `auth` : un serveur compromis ne
--               lit ni empreintes de mot de passe, ni sessions, ni rôles des membres.
--
-- Mots de passe lus dans l'environnement par psql (\getenv), jamais en argument (S11) ; leur présence
-- est vérifiée par apply-roles.sh, qui lance ce fichier.
\set ON_ERROR_STOP on
\getenv rmm_password RMM_DB_PASSWORD
\getenv server_password RMM_DB_SERVER_PASSWORD

-- Rôle de la console : normalement créé au premier démarrage (10-rmm-role.sh). Son mot de passe n'est
-- jamais réécrit ici (le changer : docs/exploitation/installation.md § 5).
SELECT NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rmm') AS missing_rmm \gset
\if :missing_rmm
  CREATE ROLE rmm LOGIN PASSWORD :'rmm_password';
\endif
SELECT NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rmm_data') AS missing_data \gset
\if :missing_data
  CREATE ROLE rmm_data NOLOGIN;
\endif
SELECT NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rmm_server') AS missing_server \gset
\if :missing_server
  CREATE ROLE rmm_server LOGIN;
\endif

BEGIN;
-- Mot de passe de rmm-server : celui de .env (changer la valeur puis `docker compose up -d` suffit).
ALTER ROLE rmm_server WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS
  PASSWORD :'server_password';
ALTER ROLE rmm_data WITH NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
ALTER ROLE rmm_server SET role = 'rmm_data';
GRANT rmm_data TO rmm_server;
GRANT rmm_data TO rmm;
-- rmm-server ne doit jamais devenir la console : aucune appartenance dans ce sens.
REVOKE rmm FROM rmm_server;
REVOKE rmm FROM rmm_data;
-- Base (quel que soit son nom) à la console ; `CREATE SCHEMA IF NOT EXISTS rmm` (migrations de
-- rmm-server) exige le droit CREATE sur la base.
DO $$
BEGIN
  EXECUTE format('ALTER DATABASE %I OWNER TO rmm', current_database());
  EXECUTE format('GRANT CONNECT, CREATE ON DATABASE %I TO rmm_data', current_database());
END
$$;

-- Schéma du parc : à rmm_data, avec tout son contenu (une installation antérieure ou une base restaurée
-- l'ont au nom de `rmm`). Les séquences d'une colonne suivent leur table ; les types de ligne des tables
-- et les tableaux de types ne se changent pas à part.
DO $$
DECLARE
  obj record;
BEGIN
  IF to_regnamespace('rmm') IS NULL THEN
    RETURN;
  END IF;
  EXECUTE 'ALTER SCHEMA rmm OWNER TO rmm_data';
  FOR obj IN
    SELECT c.relname, c.relkind FROM pg_class c
    WHERE c.relnamespace = 'rmm'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
      AND NOT (c.relkind = 'S' AND EXISTS (
        SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid
          AND d.deptype IN ('a', 'i')))
      AND pg_get_userbyid(c.relowner) <> 'rmm_data'
  LOOP
    EXECUTE format('ALTER %s rmm.%I OWNER TO rmm_data',
      CASE obj.relkind WHEN 'v' THEN 'VIEW' WHEN 'm' THEN 'MATERIALIZED VIEW'
        WHEN 'f' THEN 'FOREIGN TABLE' WHEN 'S' THEN 'SEQUENCE' ELSE 'TABLE' END,
      obj.relname);
  END LOOP;
  FOR obj IN
    SELECT p.oid::regprocedure AS signature FROM pg_proc p
    WHERE p.pronamespace = 'rmm'::regnamespace AND pg_get_userbyid(p.proowner) <> 'rmm_data'
  LOOP
    EXECUTE format('ALTER ROUTINE %s OWNER TO rmm_data', obj.signature);
  END LOOP;
  FOR obj IN
    SELECT t.oid::regtype AS name FROM pg_type t
    WHERE t.typnamespace = 'rmm'::regnamespace AND t.typelem = 0
      AND (t.typtype IN ('e', 'd', 'r')
        OR (t.typtype = 'c' AND (SELECT c.relkind FROM pg_class c WHERE c.oid = t.typrelid) = 'c'))
      AND pg_get_userbyid(t.typowner) <> 'rmm_data'
  LOOP
    EXECUTE format('ALTER TYPE %s OWNER TO rmm_data', obj.name);
  END LOOP;
END
$$;

-- Schéma de la console : fermé à tout autre rôle que `rmm` (et aux superutilisateurs).
DO $$
BEGIN
  IF to_regnamespace('auth') IS NOT NULL THEN
    EXECUTE 'ALTER SCHEMA auth OWNER TO rmm';
    EXECUTE 'REVOKE ALL ON SCHEMA auth FROM PUBLIC, rmm_data, rmm_server';
    EXECUTE 'REVOKE ALL ON ALL TABLES IN SCHEMA auth FROM PUBLIC, rmm_data, rmm_server';
    EXECUTE 'REVOKE ALL ON ALL SEQUENCES IN SCHEMA auth FROM PUBLIC, rmm_data, rmm_server';
  END IF;
END
$$;
-- Schéma `public` : rien à y créer pour rmm-server.
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
COMMIT;
\echo 'rôles PostgreSQL : rmm (console), rmm_server (rmm-server, sans accès à auth), rmm_data (schéma rmm)'
