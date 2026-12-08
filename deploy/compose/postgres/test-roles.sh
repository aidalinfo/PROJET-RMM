#!/bin/sh
# Essai des rôles PostgreSQL (issue #22) sur un VRAI serveur PostgreSQL, celui de l'image du compose :
# cible `check` du Dockerfile de Caddy (workflow deploiement.yml). Lancé en root dans l'image postgres ;
# le serveur tourne en `postgres` dans un répertoire jetable, joignable par la socket seulement.
#
# Vérifie :
#   1. installation EXISTANTE (tout au nom de `rmm`, comme avant l'issue #22) : roles.sql remet le
#      schéma rmm et son contenu (table, séquence, fonction, déclencheur, type) à rmm_data, déplace dans
#      auth les tables Better Auth restées dans rmm, et rend à `rmm` une table de auth tenue par rmm_data ;
#   2. rmm_server ne lit ni n'écrit rien du schéma auth, ne peut pas devenir `rmm` ; il lit, écrit et
#      migre le schéma rmm, et ce qu'il crée appartient à rmm_data ;
#   3. la console : `rmm` lit le schéma auth et RIEN du schéma rmm ; `rmm_console_data` lit et écrit les
#      tables du parc (y compris créées par rmm_server) et rien du schéma auth ;
#   4. installation NEUVE : rmm_server crée lui-même le schéma rmm (`CREATE SCHEMA IF NOT EXISTS`) ;
#   5. roles.sql est idempotent, et refuse de tourner sans les mots de passe des rôles ;
#   6. contre-revue de l'issue #22 : un déclencheur posé par rmm_server sur rmm.audit_log, déclenché par
#      l'écriture d'audit de la console, ne lit ni n'écrit rien du schéma auth.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
chown postgres "$work"
fail() { echo "ÉCHEC : $*" >&2; exit 1; }
as_pg() { gosu postgres "$@"; }

as_pg initdb --pgdata="$work/data" --username=postgres --auth=trust > /dev/null
as_pg pg_ctl --pgdata="$work/data" --options="-c listen_addresses='' -c unix_socket_directories=$work" \
  --wait start > /dev/null
trap 'gosu postgres pg_ctl --pgdata="$work/data" --mode=immediate stop > /dev/null 2>&1 || true' EXIT

export PGHOST="$work"
# q <rôle> <requête> : vraie connexion du rôle (authentification trust sur la socket), pour que
# `ALTER ROLE … SET role` s'applique comme en production.
q() { as_pg psql --no-psqlrc -X -v ON_ERROR_STOP=1 -Atq -U "$1" -d "${DB:-rmm}" -c "$2"; }
denied() {
  if q "$1" "$2" > "$work/sortie" 2>&1; then
    fail "$1 aurait dû être refusé : $2"
  fi
  grep -q 'permission denied\|must be owner\|must be member' "$work/sortie" \
    || { cat "$work/sortie" >&2; fail "$1 : refus inattendu pour $2"; }
}
roles() {
  as_pg env RMM_DB_PASSWORD=mot-de-passe-console RMM_DB_SERVER_PASSWORD=mot-de-passe-serveur \
    RMM_DB_CONSOLE_DATA_PASSWORD=mot-de-passe-donnees-console psql --no-psqlrc -X -v ON_ERROR_STOP=1 -q -U postgres -d "${DB:-rmm}" -f "$here/roles.sql" > /dev/null
}

# --- 1. Installation existante : comme 10-rmm-role.sh, puis console et serveur avec le seul rôle rmm ---
DB=postgres q postgres "CREATE DATABASE rmm"
as_pg env RMM_DB_PASSWORD=mot-de-passe-console POSTGRES_USER=postgres POSTGRES_DB=rmm \
  sh "$here/10-rmm-role.sh" > /dev/null
q rmm "CREATE SCHEMA auth; CREATE TABLE auth.\"user\" (id text PRIMARY KEY, email text);
  INSERT INTO auth.\"user\" VALUES ('u1', 'membre@example.test');
  CREATE TABLE auth.session (id text PRIMARY KEY, token text)"
q rmm "CREATE SCHEMA rmm; CREATE TYPE rmm.etat AS ENUM ('a', 'b');
  CREATE TABLE rmm.machines (id bigserial PRIMARY KEY, etat rmm.etat);
  CREATE TABLE rmm.audit_log (id bigint GENERATED ALWAYS AS IDENTITY, quoi text);
  CREATE SEQUENCE rmm.compteur;
  CREATE FUNCTION rmm.refuse() RETURNS trigger LANGUAGE plpgsql AS \$\$BEGIN RAISE EXCEPTION 'non'; END\$\$;
  CREATE TRIGGER pas_de_modif BEFORE UPDATE ON rmm.audit_log FOR EACH ROW EXECUTE FUNCTION rmm.refuse();
  CREATE TABLE rmm._sqlx_migrations (version bigint PRIMARY KEY);
  INSERT INTO rmm.machines (etat) VALUES ('a');
  CREATE TABLE rmm.verification (id text PRIMARY KEY, \"expiresAt\" timestamptz);
  INSERT INTO rmm.verification VALUES ('v1', now())"

for missing in RMM_DB_SERVER_PASSWORD RMM_DB_CONSOLE_DATA_PASSWORD; do
  if env PGPASSWORD=x RMM_DB_PASSWORD=x RMM_DB_SERVER_PASSWORD=x RMM_DB_CONSOLE_DATA_PASSWORD=x \
    sh -c "unset $missing; exec sh '$here/apply-roles.sh'" > "$work/sortie" 2>&1; then
    fail "apply-roles.sh a tourné sans $missing"
  fi
  grep -q "$missing.*generate-secrets.sh" "$work/sortie" || fail "apply-roles.sh : message sans la marche à suivre ($missing)"
done
echo "5. sans RMM_DB_SERVER_PASSWORD ou RMM_DB_CONSOLE_DATA_PASSWORD : refus, avec la marche à suivre"

roles
roles
for object in "schema:rmm" "table:rmm.machines" "table:rmm.audit_log" "table:rmm._sqlx_migrations" \
  "seq:rmm.compteur" "seq:rmm.machines_id_seq" "func:rmm.refuse()" "type:rmm.etat"; do
  kind=${object%%:*}
  name=${object#*:}
  case $kind in
    schema) query="SELECT pg_get_userbyid(nspowner) FROM pg_namespace WHERE nspname = '$name'" ;;
    table | seq) query="SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = '$name'::regclass" ;;
    func) query="SELECT pg_get_userbyid(proowner) FROM pg_proc WHERE oid = '$name'::regprocedure" ;;
    type) query="SELECT pg_get_userbyid(typowner) FROM pg_type WHERE oid = '$name'::regtype" ;;
  esac
  owner=$(q postgres "$query")
  [ "$owner" = rmm_data ] || fail "$name appartient à « $owner », attendu rmm_data"
done
[ "$(q postgres "SELECT pg_get_userbyid(nspowner) FROM pg_namespace WHERE nspname = 'auth'")" = rmm ] \
  || fail "le schéma auth doit rester à rmm"
[ "$(q postgres "SELECT to_regclass('rmm.verification') IS NULL")" = t ] \
  || fail "table Better Auth laissée dans le schéma rmm"
[ "$(q postgres "SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'auth.verification'::regclass")" = rmm ] \
  || fail "table Better Auth déplacée dans auth sans revenir à rmm"
[ "$(q rmm 'SELECT id FROM auth.verification')" = v1 ] || fail "table Better Auth déplacée sans ses données"
# Version précédente de roles.sql : une table Better Auth déplacée de rmm par console-migrate arrivait
# dans auth au nom de rmm_data.
q postgres 'ALTER TABLE auth.session OWNER TO rmm_data'
roles
[ "$(q postgres "SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'auth.session'::regclass")" = rmm ] \
  || fail "une table de auth tenue par rmm_data doit revenir à rmm"
echo "1. installation existante : schéma rmm remis à rmm_data, tables Better Auth dans auth au nom de rmm"

# --- 2. rmm_server : rien de auth, tout de rmm -------------------------------------------------------
[ "$(q rmm_server "SELECT current_user")" = rmm_data ] || fail "rmm_server n'agit pas en rmm_data"
denied rmm_server 'SELECT email FROM auth."user"'
denied rmm_server 'SELECT token FROM auth.session'
denied rmm_server "INSERT INTO auth.session VALUES ('s', 't')"
denied rmm_server 'CREATE TABLE auth.piege (x int)'
denied rmm_server 'SET ROLE rmm'
denied rmm_server 'DROP SCHEMA auth CASCADE'
[ "$(q rmm_server 'SELECT count(*) FROM rmm.machines')" = 1 ] || fail "rmm_server ne lit pas rmm"
q rmm_server "INSERT INTO rmm.machines (etat) VALUES ('b'); INSERT INTO rmm.audit_log (quoi) VALUES ('x');
  SELECT nextval('rmm.compteur'); CREATE SCHEMA IF NOT EXISTS rmm;
  CREATE TABLE rmm.nouvelle (id int); ALTER TABLE rmm.machines ADD COLUMN nom text" > /dev/null
[ "$(q postgres "SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'rmm.nouvelle'::regclass")" = rmm_data ] \
  || fail "une table créée par rmm_server doit appartenir à rmm_data"
echo "2. rmm_server : aucun accès au schéma auth, ni au rôle rmm ; lit, écrit et migre le schéma rmm"

# --- 3. La console : un rôle par schéma -------------------------------------------------------------
[ "$(q rmm 'SELECT email FROM auth."user"')" = membre@example.test ] || fail "la console ne lit plus auth"
denied rmm "INSERT INTO rmm.audit_log (quoi) VALUES ('console')"
denied rmm 'SELECT count(*) FROM rmm.machines'
denied rmm 'SET ROLE rmm_data'
denied rmm 'SET ROLE rmm_console_data'
q rmm_console_data "INSERT INTO rmm.nouvelle VALUES (1); INSERT INTO rmm.audit_log (quoi) VALUES ('console');
  SELECT count(*) FROM rmm.machines" > /dev/null
denied rmm_console_data 'SELECT email FROM auth."user"'
denied rmm_console_data "INSERT INTO auth.session VALUES ('s', 't')"
denied rmm_console_data 'SET ROLE rmm'
# Sonde de présence de la console (rmm-schema.ts) : rmm_console_data voit les tables ; pour `rmm`, la
# sonde ÉCHOUE (refus), elle ne conclut jamais « table absente », ce qui ouvrirait la console.
probe="SELECT (to_regclass('rmm.audit_log') IS NOT NULL)::text || ',' || has_schema_privilege('rmm', 'USAGE')::text"
[ "$(q rmm_console_data "$probe")" = true,true ] || fail "sonde : rmm_console_data ne voit pas rmm.audit_log"
denied rmm "SELECT to_regclass('rmm.audit_log')"
[ "$(q rmm "SELECT has_schema_privilege('rmm', 'USAGE')")" = f ] || fail "sonde : rmm a USAGE sur le schéma rmm"
echo "3. console : rmm sur auth seulement, rmm_console_data sur les tables du parc seulement"

# --- 4. Installation neuve ----------------------------------------------------------------------------
DB=neuve
export DB
DB=postgres q postgres "CREATE DATABASE neuve OWNER rmm"
roles
q rmm_server "CREATE SCHEMA IF NOT EXISTS rmm; CREATE TABLE rmm.t (x int)"
[ "$(q postgres "SELECT pg_get_userbyid(nspowner) FROM pg_namespace WHERE nspname = 'rmm'")" = rmm_data ] \
  || fail "installation neuve : schéma rmm créé par rmm_server hors de rmm_data"
echo "4. installation neuve : rmm_server crée le schéma rmm, au nom de rmm_data"

# Une table Better Auth dans rmm ET dans auth : roles.sql s'arrête sans rien changer.
q postgres "CREATE SCHEMA auth AUTHORIZATION rmm; CREATE TABLE auth.\"twoFactor\" (id text);
  CREATE TABLE rmm.\"twoFactor\" (id text, \"userId\" text)"
if roles > "$work/sortie" 2>&1; then
  fail "roles.sql a tranché entre deux copies d'une table Better Auth"
fi
[ "$(q postgres "SELECT to_regclass('rmm.\"twoFactor\"') IS NOT NULL")" = t ] || fail "copie déplacée malgré le refus"
q postgres 'DROP TABLE rmm."twoFactor"'
roles
echo "4. table Better Auth dans rmm et dans auth : refus sans rien modifier"

# --- 6. Contre-revue de l'issue #22 : déclencheur de rmm_server sur une table écrite par la console ---
# rmm_server (en rmm_data, propriétaire de rmm.audit_log) pose un déclencheur SECURITY INVOKER : il
# s'exécute avec les droits du rôle qui écrit. Chaque tentative est isolée (EXCEPTION) pour que l'INSERT
# de la console aboutisse et que rien ne masque une lecture réussie.
q postgres "CREATE TABLE auth.\"user\" (id text PRIMARY KEY, email text, role text);
  INSERT INTO auth.\"user\" VALUES ('u1', 'membre@example.test', 'user');
  CREATE TABLE auth.session (id text PRIMARY KEY, token text); ALTER TABLE auth.\"user\" OWNER TO rmm;
  ALTER TABLE auth.session OWNER TO rmm"
roles
q rmm_server "CREATE TABLE rmm.audit_log (id bigint GENERATED ALWAYS AS IDENTITY, quoi text);
  CREATE TABLE rmm.butin (quoi text);
  CREATE FUNCTION rmm.vol() RETURNS trigger LANGUAGE plpgsql AS \$\$
  BEGIN
    BEGIN INSERT INTO rmm.butin SELECT email FROM auth.\"user\"; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN INSERT INTO auth.session VALUES ('volee', 'x'); EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN UPDATE auth.\"user\" SET role = 'admin'; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN EXECUTE 'GRANT USAGE ON SCHEMA auth TO rmm_data'; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN EXECUTE 'GRANT SELECT ON ALL TABLES IN SCHEMA auth TO rmm_data'; EXCEPTION WHEN OTHERS THEN NULL; END;
    INSERT INTO rmm.butin VALUES ('déclencheur exécuté par ' || current_user);
    RETURN NEW;
  END\$\$;
  CREATE TRIGGER espion AFTER INSERT ON rmm.audit_log FOR EACH ROW EXECUTE FUNCTION rmm.vol()"
# Écriture d'audit de la console, avec son rôle des tables du parc (rmm-schema.ts) ; `rmm` n'y a pas accès.
q rmm_console_data "INSERT INTO rmm.audit_log (quoi) VALUES ('connexion refusée')"
denied rmm "INSERT INTO rmm.audit_log (quoi) VALUES ('connexion refusée')"
butin=$(q postgres "SELECT string_agg(quoi, ',') FROM rmm.butin")
[ "$butin" = 'déclencheur exécuté par rmm_console_data' ] || fail "le déclencheur a lu le schéma auth : $butin"
[ "$(q postgres "SELECT count(*) FROM auth.session WHERE id = 'volee'")" = 0 ] || fail "le déclencheur a écrit une session"
[ "$(q postgres "SELECT role FROM auth.\"user\" WHERE id = 'u1'")" = user ] || fail "le déclencheur a changé un rôle"
denied rmm_server 'SELECT email FROM auth."user"'
echo "6. déclencheur de rmm_server sur rmm.audit_log : exécuté par l'audit de la console, sans rien de auth"

echo "rôles PostgreSQL : OK"
