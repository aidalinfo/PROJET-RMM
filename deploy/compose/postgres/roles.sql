-- Rôles PostgreSQL de l'instance (issue #22, ADR 0031). Lancé en SUPERUTILISATEUR par le service
-- `db-roles` de docker-compose.yml à chaque `docker compose up`, avant rmm-server et la console :
-- idempotent, il crée ce qui manque et remet les propriétés en ordre (installation existante, base
-- restaurée par deploy/backup/restaurer.sh, qui l'appelle aussi AVANT de remplir la base, issue #368).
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
--
-- Une table déplacée passe à la console, avec le code qu'elle porte : or rmm-server écrit dans `rmm`
-- (issue #300). Deux conditions donc :
--   1. son nom est dans la liste FERMÉE `known` : les tables que la console créait avant le schéma `auth`
--      (ADR 0013). Ne JAMAIS y ajouter une table plus récente : elle naît dans `auth`, et son nom ici
--      permettrait de la créer d'avance dans `rmm`. Toute autre table à colonne en majuscules reste dans
--      `rmm`, avec un avertissement ;
--   2. elle ne porte que ce que `db:migrate` posait : colonnes de types et collations intégrés, défauts
--      constants ou date courante, clés, index sur colonnes. Déclencheur, règle, politique, contrainte CHECK, expression…
--      arrêtent tout, sans rien modifier. Une expression n'est pas jugée à ses fonctions : certaines, de
--      pg_catalog (`query_to_xml`), exécutent le SQL qu'on leur passe.
-- Une table présente dans les deux schémas arrête tout aussi.
-- Joué aussi par apps/console/tests/integration/roles-sql.spec.ts sur les vraies tables de Better Auth, qui
-- remplace les trois premières constantes : tout nom de schéma ou de rôle passe par elles.
-- >>> tables Better Auth historiques
DO $$
DECLARE
  src CONSTANT text := 'rmm';
  dst CONSTANT text := 'auth';
  dst_owner CONSTANT text := 'rmm';
  known CONSTANT text[] := ARRAY['user', 'session', 'account', 'verification', 'organization', 'member',
    'invitation', 'twoFactor', 'jwks', 'subscription', 'billingEvent'];
  -- Défauts admis, tels que pg_get_expr les écrit avec le search_path figé plus haut.
  plain_default CONSTANT text :=
    '^(CURRENT_TIMESTAMP|now[(][)]|true|false|[0-9]+([.][0-9]+)?|''([^'']|'''')*''::[a-z ]+)$';
  -- Seul index partiel posé par la console (ensureBillingConstraints, billing.ts).
  billing_predicate CONSTANT text := '(status = ANY (ARRAY[''active''::text, ''trialing''::text]))';
  tbl text;
  rel oid;
  unexpected text;
BEGIN
  FOREACH tbl IN ARRAY known LOOP
    CONTINUE WHEN NOT EXISTS (SELECT 1 FROM pg_catalog.pg_class c
      WHERE c.relnamespace = src::regnamespace AND c.relname = tbl AND c.relkind IN ('r', 'p'));
    IF pg_catalog.to_regclass(pg_catalog.format('%I.%I', dst, tbl)) IS NOT NULL THEN
      RAISE EXCEPTION 'table Better Auth « % » présente dans les schémas % et % : rien n''a été modifié (docs/exploitation/installation.md, schéma des tables Better Auth)', tbl, src, dst;
    END IF;
    -- Verrou AVANT le contrôle : rmm-server peut tourner pendant un `up` et poser un déclencheur entre
    -- le contrôle et le déplacement.
    EXECUTE pg_catalog.format('LOCK TABLE ONLY %I.%I IN ACCESS EXCLUSIVE MODE', src, tbl);
    rel := pg_catalog.to_regclass(pg_catalog.format('%I.%I', src, tbl))::oid;
    SELECT pg_catalog.string_agg(found.what, ', ' ORDER BY found.what) INTO unexpected FROM (
      SELECT 'partition/inheritance' AS what
        WHERE EXISTS (SELECT 1 FROM pg_catalog.pg_class c WHERE c.oid = rel AND c.relkind <> 'r')
          OR EXISTS (SELECT 1 FROM pg_catalog.pg_inherits i WHERE rel IN (i.inhrelid, i.inhparent))
      UNION ALL
      SELECT pg_catalog.format('trigger %I', t.tgname) FROM pg_catalog.pg_trigger t
        WHERE t.tgrelid = rel AND NOT t.tgisinternal
      UNION ALL
      SELECT pg_catalog.format('rule %I', r.rulename) FROM pg_catalog.pg_rewrite r WHERE r.ev_class = rel
      UNION ALL
      SELECT pg_catalog.format('policy %I', p.polname) FROM pg_catalog.pg_policy p WHERE p.polrelid = rel
      UNION ALL
      SELECT 'row level security' FROM pg_catalog.pg_class c
        WHERE c.oid = rel AND (c.relrowsecurity OR c.relforcerowsecurity)
      UNION ALL
      -- Clé primaire, unicité, NOT NULL (PostgreSQL 18) et clés étrangères entre tables de la liste.
      SELECT pg_catalog.format('constraint %I', k.conname) FROM pg_catalog.pg_constraint k
        WHERE k.conrelid = rel AND k.contype NOT IN ('p', 'u', 'n', 'f')
      UNION ALL
      SELECT pg_catalog.format('foreign key %I', k.conname) FROM pg_catalog.pg_constraint k
        WHERE k.contype = 'f' AND rel IN (k.conrelid, k.confrelid)
          AND EXISTS (SELECT 1 FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
            WHERE c.oid IN (k.conrelid, k.confrelid) AND NOT (n.nspname IN (src, dst) AND c.relname = ANY (known)))
      UNION ALL
      SELECT pg_catalog.format('column type %I', a.attname) FROM pg_catalog.pg_attribute a
        JOIN pg_catalog.pg_type t ON t.oid = a.atttypid
        WHERE a.attrelid = rel AND a.attnum > 0 AND NOT a.attisdropped
          AND t.typnamespace <> 'pg_catalog'::regnamespace
      UNION ALL
      SELECT pg_catalog.format('typed table (OF %s)', c.reloftype::regtype) FROM pg_catalog.pg_class c
        WHERE c.oid = rel AND c.reloftype <> 0
      UNION ALL
      SELECT pg_catalog.format('column collation %I', a.attname) FROM pg_catalog.pg_attribute a
        JOIN pg_catalog.pg_collation l ON l.oid = a.attcollation
        WHERE a.attrelid = rel AND a.attnum > 0 AND NOT a.attisdropped
          AND l.collnamespace <> 'pg_catalog'::regnamespace
      UNION ALL
      SELECT pg_catalog.format('column default %I', a.attname) FROM pg_catalog.pg_attribute a
        JOIN pg_catalog.pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
        WHERE a.attrelid = rel
          AND (a.attgenerated <> '' OR pg_catalog.pg_get_expr(d.adbin, d.adrelid) !~ plain_default)
      UNION ALL
      SELECT pg_catalog.format('index %I', c.relname) FROM pg_catalog.pg_index i
        JOIN pg_catalog.pg_class c ON c.oid = i.indexrelid
        WHERE i.indrelid = rel AND (i.indexprs IS NOT NULL
          OR (i.indpred IS NOT NULL AND pg_catalog.pg_get_expr(i.indpred, i.indrelid) <> billing_predicate)
          OR EXISTS (SELECT 1 FROM pg_catalog.pg_opclass o
            WHERE o.oid = ANY (i.indclass::oid[]) AND o.opcnamespace <> 'pg_catalog'::regnamespace)
          OR EXISTS (SELECT 1 FROM pg_catalog.pg_collation l
            WHERE l.oid = ANY (i.indcollation::oid[]) AND l.collnamespace <> 'pg_catalog'::regnamespace))
      UNION ALL
      SELECT pg_catalog.format('statistics %I', s.stxname) FROM pg_catalog.pg_statistic_ext s WHERE s.stxrelid = rel
    ) found;
    IF unexpected IS NOT NULL THEN
      RAISE EXCEPTION 'table Better Auth « % » du schéma % non déplacée vers % : elle porte des éléments que la console n''a pas créés (%). Rien n''a été modifié (docs/exploitation/installation.md § 13)', tbl, src, dst, unexpected
        USING HINT = pg_catalog.format('Better Auth table "%s" was not moved from schema %s to %s: it carries objects the console never created (%s). Nothing was changed.', tbl, src, dst, unexpected);
    END IF;
    IF pg_catalog.to_regnamespace(dst) IS NULL THEN
      EXECUTE pg_catalog.format('CREATE SCHEMA %I AUTHORIZATION %I', dst, dst_owner);
    END IF;
    EXECUTE pg_catalog.format('ALTER TABLE %I.%I SET SCHEMA %I', src, tbl, dst);
    RAISE NOTICE 'table Better Auth « % » déplacée de % vers %', tbl, src, dst;
  END LOOP;
  -- Les migrations de rmm-server n'écrivent que des noms en minuscules.
  FOR tbl IN
    SELECT c.relname FROM pg_catalog.pg_class c
    WHERE c.relnamespace = src::regnamespace AND c.relkind IN ('r', 'p')
      AND EXISTS (SELECT 1 FROM pg_catalog.pg_attribute a WHERE a.attrelid = c.oid AND a.attnum > 0
        AND NOT a.attisdropped AND a.attname <> pg_catalog.lower(a.attname))
    ORDER BY c.relname
  LOOP
    RAISE WARNING 'table inattendue « % » dans le schéma % (colonnes en majuscules) : laissée en place, hors de %', tbl, src, dst
      USING HINT = pg_catalog.format('Unexpected table "%s" in schema %s (upper-case columns): left in place, not moved to %s.', tbl, src, dst);
  END LOOP;
END
$$;
-- <<< tables Better Auth historiques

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
