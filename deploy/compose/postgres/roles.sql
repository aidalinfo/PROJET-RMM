-- Rôles PostgreSQL de l'instance (issue #22, ADR 0031). Lancé en SUPERUTILISATEUR par le service
-- `db-roles` de docker-compose.yml à chaque `docker compose up`, avant rmm-server et la console :
-- idempotent, il crée ce qui manque et remet les propriétés en ordre (installation existante, base
-- restaurée par `pg_restore --username=rmm --no-owner`).
--
--   rmm_data          NOLOGIN. Propriétaire du schéma `rmm` et de tout ce qu'il contient.
--   rmm               LOGIN, la console (`DATABASE_URL`). Propriétaire de la base et du schéma `auth`
--                     (Better Auth, ADR 0013). AUCUN droit sur le schéma `rmm`, et pas membre de rmm_data.
--   rmm_console_data  LOGIN, la console pour les tables du parc (`RMM_DATA_DATABASE_URL` : audit, liste
--                     d'IP, accès des agents IA…). Membre de rmm_data ; AUCUN droit sur le schéma `auth`.
--   rmm_server        LOGIN, rmm-server. Membre de rmm_data seulement, et chaque session agit EN rmm_data
--                     (`ALTER ROLE … SET role`) : ce que ses migrations créent appartient à rmm_data, donc
--                     reste accessible à rmm_console_data. AUCUN droit sur le schéma `auth`.
--
-- Pourquoi deux rôles pour la console (contre-revue de l'issue #22) : rmm-server, propriétaire des tables
-- du parc, peut y poser un déclencheur, une règle, une valeur par défaut, un index sur expression ou
-- substituer une vue. Le code ainsi posé s'exécute avec les droits du rôle QUI écrit ou lit la table. Le
-- rôle qui touche `auth` ne lit ni n'écrit donc jamais un objet de `rmm_data` ; celui qui touche `rmm` n'a
-- rien de plus que rmm_data. Un rmm-server compromis ne lit ni empreintes de mot de passe, ni sessions,
-- ni secrets TOTP, et n'écrit ni rôles ni sessions, même par la console (test-roles.sh, étape 6).
--
-- Mots de passe lus dans l'environnement par psql (\getenv), jamais en argument (S11) ; leur présence
-- est vérifiée par apply-roles.sh, qui lance ce fichier.
\set ON_ERROR_STOP on
-- Session SUPERUTILISATEUR : aucun nom (fonction, opérateur, type, table) ne se résout dans un schéma
-- qu'un rôle applicatif peut écrire (issue #149, CVE-2018-1058). Sans ce réglage, le search_path par
-- défaut (`"$user", public`, ou celui posé sur la base par son propriétaire, la console) laisserait une
-- fonction `lower(name)` de `postgres` ou de `public` l'emporter sur pg_catalog.lower(text) et
-- s'exécuter ici en superutilisateur. pg_temp en dernier : la fonction temporaire est appelée qualifiée.
SET search_path = pg_catalog, pg_temp;
\getenv rmm_password RMM_DB_PASSWORD
\getenv server_password RMM_DB_SERVER_PASSWORD
\getenv console_data_password RMM_DB_CONSOLE_DATA_PASSWORD

-- Rôle de la console : normalement créé au premier démarrage (10-rmm-role.sh). Son mot de passe n'est
-- jamais réécrit ici (le changer : docs/exploitation/installation.md § 5).
SELECT NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'rmm') AS missing_rmm \gset
\if :missing_rmm
  CREATE ROLE rmm LOGIN PASSWORD :'rmm_password';
\endif
SELECT NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'rmm_data') AS missing_data \gset
\if :missing_data
  CREATE ROLE rmm_data NOLOGIN;
\endif
SELECT NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'rmm_server') AS missing_server \gset
\if :missing_server
  CREATE ROLE rmm_server LOGIN;
\endif
SELECT NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'rmm_console_data') AS missing_console_data \gset
\if :missing_console_data
  CREATE ROLE rmm_console_data LOGIN;
\endif

BEGIN;
-- Mot de passe de rmm-server : celui de .env (changer la valeur puis `docker compose up -d` suffit).
ALTER ROLE rmm_server WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS
  PASSWORD :'server_password';
ALTER ROLE rmm_console_data WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS
  PASSWORD :'console_data_password';
ALTER ROLE rmm_data WITH NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
ALTER ROLE rmm_server SET role = 'rmm_data';
GRANT rmm_data TO rmm_server;
GRANT rmm_data TO rmm_console_data;
-- Le rôle de `auth` ne doit plus agir en rmm_data (il l'était avant la contre-revue de l'issue #22).
REVOKE rmm_data FROM rmm;
-- Ni rmm-server ni les tables du parc ne doivent devenir le rôle de `auth` : aucune appartenance.
REVOKE rmm FROM rmm_server;
REVOKE rmm FROM rmm_data;
REVOKE rmm FROM rmm_console_data;
-- Base (quel que soit son nom) à la console. rmm_data s'y connecte mais n'y crée aucun schéma (issue
-- #149) : un schéma `postgres` posé par rmm-server entrerait dans le search_path par défaut (`"$user"`)
-- de toute session superutilisateur. Le droit, donné par les versions précédentes, est retiré ; le
-- schéma rmm est créé plus bas, par ce fichier.
DO $$
BEGIN
  EXECUTE pg_catalog.format('ALTER DATABASE %I OWNER TO rmm', pg_catalog.current_database());
  EXECUTE pg_catalog.format('GRANT CONNECT ON DATABASE %I TO rmm_data', pg_catalog.current_database());
  EXECUTE pg_catalog.format('REVOKE CREATE ON DATABASE %I FROM rmm_data, rmm_server, rmm_console_data',
    pg_catalog.current_database());
END
$$;

-- Schéma du parc, créé ici au nom de rmm_data : rmm-server ne le crée que s'il manque
-- (crates/server-core/src/db.rs), ce qu'il n'a plus le droit de faire sur cette installation.
CREATE SCHEMA IF NOT EXISTS rmm AUTHORIZATION rmm_data;

-- Remet un schéma et tout son contenu à un rôle. Les séquences d'une colonne suivent leur table ; les
-- types de ligne des tables et les tableaux de types ne se changent pas à part. Fonction temporaire de
-- cette session (pg_temp), disparue à sa fin.
CREATE FUNCTION pg_temp.give_schema(nsp text, new_owner text) RETURNS void LANGUAGE plpgsql
  SET search_path = pg_catalog, pg_temp AS $$
DECLARE
  obj record;
BEGIN
  EXECUTE pg_catalog.format('ALTER SCHEMA %I OWNER TO %I', nsp, new_owner);
  FOR obj IN
    SELECT c.relname, c.relkind FROM pg_catalog.pg_class c
    WHERE c.relnamespace = nsp::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
      AND NOT (c.relkind = 'S' AND EXISTS (
        SELECT 1 FROM pg_catalog.pg_depend d WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid
          AND d.deptype IN ('a', 'i')))
      AND pg_catalog.pg_get_userbyid(c.relowner) <> new_owner
  LOOP
    EXECUTE pg_catalog.format('ALTER %s %I.%I OWNER TO %I',
      CASE obj.relkind WHEN 'v' THEN 'VIEW' WHEN 'm' THEN 'MATERIALIZED VIEW'
        WHEN 'f' THEN 'FOREIGN TABLE' WHEN 'S' THEN 'SEQUENCE' ELSE 'TABLE' END,
      nsp, obj.relname, new_owner);
  END LOOP;
  FOR obj IN
    SELECT p.oid::regprocedure AS signature FROM pg_catalog.pg_proc p
    WHERE p.pronamespace = nsp::regnamespace AND pg_catalog.pg_get_userbyid(p.proowner) <> new_owner
  LOOP
    EXECUTE pg_catalog.format('ALTER ROUTINE %s OWNER TO %I', obj.signature, new_owner);
  END LOOP;
  FOR obj IN
    SELECT t.oid::regtype AS name FROM pg_catalog.pg_type t
    WHERE t.typnamespace = nsp::regnamespace AND t.typelem = 0
      AND (t.typtype IN ('e', 'd', 'r')
        OR (t.typtype = 'c' AND (SELECT c.relkind FROM pg_catalog.pg_class c WHERE c.oid = t.typrelid) = 'c'))
      AND pg_catalog.pg_get_userbyid(t.typowner) <> new_owner
  LOOP
    EXECUTE pg_catalog.format('ALTER TYPE %s OWNER TO %I', obj.name, new_owner);
  END LOOP;
END
$$;

-- Tables Better Auth restées dans `rmm` (installation antérieure au schéma `auth`, recette du
-- 2026-11-28) : elles vont dans `auth` AVANT que le schéma rmm passe à rmm_data. Les remettre à
-- rmm_data les ouvrirait à rmm-server, et `console-migrate`, qui les déplaçait, n'a plus accès à `rmm`.
-- Reconnues à leurs colonnes en camelCase (`userId`, `expiresAt`…) : les migrations de rmm-server
-- n'écrivent que des noms en minuscules. Une table présente dans les deux schémas arrête tout.
DO $$
DECLARE
  obj record;
BEGIN
  FOR obj IN
    SELECT c.relname FROM pg_catalog.pg_class c
    WHERE c.relnamespace = 'rmm'::regnamespace AND c.relkind IN ('r', 'p')
      AND EXISTS (SELECT 1 FROM pg_catalog.pg_attribute a WHERE a.attrelid = c.oid AND a.attnum > 0
        AND NOT a.attisdropped AND a.attname <> pg_catalog.lower(a.attname))
  LOOP
    IF pg_catalog.to_regnamespace('auth') IS NULL THEN
      EXECUTE 'CREATE SCHEMA auth AUTHORIZATION rmm';
    END IF;
    IF pg_catalog.to_regclass(pg_catalog.format('auth.%I', obj.relname)) IS NOT NULL THEN
      RAISE EXCEPTION 'table Better Auth « % » présente dans les schémas rmm et auth : rien n''a été modifié (docs/exploitation/installation.md, schéma des tables Better Auth)', obj.relname;
    END IF;
    EXECUTE pg_catalog.format('ALTER TABLE rmm.%I SET SCHEMA auth', obj.relname);
    RAISE NOTICE 'table Better Auth « % » déplacée de rmm vers auth', obj.relname;
  END LOOP;
END
$$;

-- Schéma du parc : à rmm_data, avec tout son contenu (une installation antérieure ou une base restaurée
-- l'ont au nom de `rmm`). Le rôle `rmm` n'y garde aucun droit.
DO $$
BEGIN
  PERFORM pg_temp.give_schema('rmm', 'rmm_data');
  EXECUTE 'REVOKE ALL ON SCHEMA rmm FROM PUBLIC, rmm';
  EXECUTE 'REVOKE ALL ON ALL TABLES IN SCHEMA rmm FROM PUBLIC, rmm';
  EXECUTE 'REVOKE ALL ON ALL SEQUENCES IN SCHEMA rmm FROM PUBLIC, rmm';
END
$$;

-- Schéma de la console : à `rmm` avec tout son contenu (une table déplacée de `rmm` par une version
-- antérieure de ce fichier y était arrivée au nom de rmm_data), fermé à tout autre rôle.
DO $$
BEGIN
  IF pg_catalog.to_regnamespace('auth') IS NOT NULL THEN
    PERFORM pg_temp.give_schema('auth', 'rmm');
    EXECUTE 'REVOKE ALL ON SCHEMA auth FROM PUBLIC, rmm_data, rmm_server, rmm_console_data';
    EXECUTE 'REVOKE ALL ON ALL TABLES IN SCHEMA auth FROM PUBLIC, rmm_data, rmm_server, rmm_console_data';
    EXECUTE 'REVOKE ALL ON ALL SEQUENCES IN SCHEMA auth FROM PUBLIC, rmm_data, rmm_server, rmm_console_data';
  END IF;
END
$$;
-- Schéma `public` : rien à y créer pour rmm-server.
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
COMMIT;
\echo 'rôles PostgreSQL : rmm (console, schéma auth), rmm_console_data (console, schéma rmm), rmm_server (rmm-server), rmm_data (propriétaire de rmm)'
