-- État des rôles et des droits d'une base PostgreSQL MANAGÉE (cluster Kubernetes, Scaleway Managed
-- PostgreSQL), sans superutilisateur ni `roles.sql` : docs/exploitation/kubernetes-postgresql.md.
-- LECTURE SEULE (transaction READ ONLY, annulée à la fin) : ne crée, ne modifie et ne supprime rien.
--
-- À lancer avec le rôle d'administration de l'instance, search_path figé aussi par l'environnement :
--   PGOPTIONS='-c search_path=pg_catalog,pg_temp' psql --no-psqlrc -X "<URL du rôle d'admin>" \
--     -f verifier-base-geree.sql
-- (URL dans une variable d'environnement ou un fichier .pgpass, jamais en argument : S11.)
--
-- Testé sur un vrai serveur par test-roles.sh (étape 8), joué par un rôle CREATEROLE NOSUPERUSER.
\set ON_ERROR_STOP on
-- Issue #149 : aucun nom ne se résout dans un schéma qu'un rôle applicatif peut écrire.
SET search_path = pg_catalog, pg_temp;
BEGIN READ ONLY;

\echo '1. Serveur et rôle de cette session'
SELECT pg_catalog.current_setting('server_version') AS version, r.rolname AS role, r.rolsuper AS superutilisateur,
  r.rolcreaterole AS createrole, r.rolcreatedb AS createdb
FROM pg_catalog.pg_roles r WHERE r.rolname = pg_catalog.current_user();

\echo '2. Base : propriétaire, et rôles de connexion qui peuvent y créer un schéma (droit CREATE)'
SELECT d.datname AS base, pg_catalog.pg_get_userbyid(d.datdba) AS proprietaire,
  (SELECT pg_catalog.string_agg(r.rolname, ', ' ORDER BY r.rolname) FROM pg_catalog.pg_roles r
    WHERE r.rolcanlogin AND NOT r.rolsuper
      AND pg_catalog.has_database_privilege(r.oid, d.oid, 'CREATE')) AS create_sur_la_base
FROM pg_catalog.pg_database d WHERE d.datname = pg_catalog.current_database();

\echo '3. Schémas : propriétaire, rôles de connexion qui peuvent y créer un objet'
SELECT n.nspname AS schema, pg_catalog.pg_get_userbyid(n.nspowner) AS proprietaire,
  (SELECT pg_catalog.string_agg(r.rolname, ', ' ORDER BY r.rolname) FROM pg_catalog.pg_roles r
    WHERE r.rolcanlogin AND NOT r.rolsuper
      AND pg_catalog.has_schema_privilege(r.oid, n.oid, 'CREATE')) AS create_dans_le_schema
FROM pg_catalog.pg_namespace n
WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
ORDER BY 1;

\echo '4. Tables et vues par schéma et par propriétaire'
SELECT n.nspname AS schema, pg_catalog.pg_get_userbyid(c.relowner) AS proprietaire, pg_catalog.count(*) AS objets
FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
  AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
GROUP BY 1, 2 ORDER BY 1, 2;

\echo '5. Rôles (hors rôles prédéfinis pg_*) et appartenances'
SELECT r.rolname AS role, r.rolcanlogin AS login, r.rolsuper AS superutilisateur, r.rolcreaterole AS createrole,
  r.rolcreatedb AS createdb,
  (SELECT pg_catalog.string_agg(pg_catalog.pg_get_userbyid(m.roleid)
      || CASE WHEN m.admin_option THEN ' (admin)' ELSE '' END, ', '
      ORDER BY pg_catalog.pg_get_userbyid(m.roleid))
    FROM pg_catalog.pg_auth_members m WHERE m.member = r.oid) AS membre_de
FROM pg_catalog.pg_roles r WHERE r.rolname !~ '^pg_' ORDER BY 1;

\echo '6. Réglages posés sur la base ou sur un rôle (ALTER DATABASE / ALTER ROLE … SET)'
SELECT COALESCE(pg_catalog.pg_get_userbyid(s.setrole), '(tous les rôles)') AS role,
  COALESCE(d.datname, '(toutes les bases)') AS base, s.setconfig AS reglages
FROM pg_catalog.pg_db_role_setting s LEFT JOIN pg_catalog.pg_database d ON d.oid = s.setdatabase
WHERE s.setdatabase IN (0, (SELECT oid FROM pg_catalog.pg_database WHERE datname = pg_catalog.current_database()))
ORDER BY 1, 2;

\echo '7. PIÈGES (issue #149) : schéma au nom d un rôle (cible de "$user" dans le search_path par défaut)'
SELECT n.nspname AS schema, pg_catalog.pg_get_userbyid(n.nspowner) AS proprietaire
FROM pg_catalog.pg_namespace n JOIN pg_catalog.pg_roles r ON r.rolname = n.nspname
ORDER BY 1;

\echo '8. PIÈGES (issue #149) : fonctions et opérateurs hors pg_catalog portant le nom d un objet de pg_catalog'
SELECT 'fonction' AS genre, p.oid::pg_catalog.regprocedure::pg_catalog.text AS objet,
  pg_catalog.pg_get_userbyid(p.proowner) AS proprietaire,
  (SELECT e.extname FROM pg_catalog.pg_depend dep JOIN pg_catalog.pg_extension e ON e.oid = dep.refobjid
    WHERE dep.classid = 'pg_catalog.pg_proc'::pg_catalog.regclass AND dep.objid = p.oid AND dep.deptype = 'e'
    LIMIT 1) AS extension
FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
  AND EXISTS (SELECT 1 FROM pg_catalog.pg_proc c
    WHERE c.pronamespace = 'pg_catalog'::pg_catalog.regnamespace AND c.proname = p.proname)
UNION ALL
SELECT 'opérateur', n.nspname || '.' || o.oprname || '(' || COALESCE(o.oprleft::pg_catalog.regtype::pg_catalog.text, 'NONE')
    || ', ' || COALESCE(o.oprright::pg_catalog.regtype::pg_catalog.text, 'NONE') || ')',
  pg_catalog.pg_get_userbyid(o.oprowner),
  (SELECT e.extname FROM pg_catalog.pg_depend dep JOIN pg_catalog.pg_extension e ON e.oid = dep.refobjid
    WHERE dep.classid = 'pg_catalog.pg_operator'::pg_catalog.regclass AND dep.objid = o.oid AND dep.deptype = 'e'
    LIMIT 1)
FROM pg_catalog.pg_operator o JOIN pg_catalog.pg_namespace n ON n.oid = o.oprnamespace
WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
  AND EXISTS (SELECT 1 FROM pg_catalog.pg_operator c
    WHERE c.oprnamespace = 'pg_catalog'::pg_catalog.regnamespace AND c.oprname = o.oprname)
ORDER BY 1, 2;

ROLLBACK;
\echo 'vérification terminée, rien n a été modifié (docs/exploitation/kubernetes-postgresql.md pour lire le résultat)'
