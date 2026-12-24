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
#   4. installation NEUVE : roles.sql crée le schéma rmm au nom de rmm_data, rmm_server y migre ;
#   5. roles.sql est idempotent, et refuse de tourner sans les mots de passe des rôles ;
#   6. contre-revue de l'issue #22 : un déclencheur posé par rmm_server sur rmm.audit_log, déclenché par
#      l'écriture d'audit de la console, ne lit ni n'écrit rien du schéma auth ;
#   7. issue #149 : une fonction `lower(name)` piégée (schéma `postgres`, `public`, search_path de la base)
#      n'est jamais appelée par la session superutilisateur de roles.sql ; rmm_server ne crée aucun schéma ;
#   8. base managée à rôle unique (Kubernetes) : verifier-base-geree.sql tourne sous un administrateur
#      CREATEROLE NOSUPERUSER (comme celui de Scaleway), ne modifie rien et signale les pièges de #149 ;
#   9. issue #301 : un vidage piégé par rmm_server (vue à la place de rmm.machines, contrainte CHECK qui
#      appelle sa fonction), restauré comme le fait deploy/backup/restaurer.sh, ne s'exécute jamais en
#      superutilisateur ; témoin : l'ancienne méthode rend rmm_server superutilisateur.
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
# Ce que fait rmm-server à chaque démarrage (crates/server-core/src/db.rs, migrate_locked) : créer le
# schéma rmm seulement s'il manque. Sans droit CREATE sur la base (issue #149), un `CREATE SCHEMA IF NOT
# EXISTS` serait refusé même schéma présent : PostgreSQL vérifie le droit avant l'existence.
server_schema='DO $$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname = $q$rmm$q$) THEN CREATE SCHEMA IF NOT EXISTS rmm; END IF; END $$'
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
  SELECT nextval('rmm.compteur'); $server_schema;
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
[ "$(q postgres "SELECT pg_get_userbyid(nspowner) FROM pg_namespace WHERE nspname = 'rmm'")" = rmm_data ] \
  || fail "installation neuve : schéma rmm absent ou hors de rmm_data après roles.sql"
q rmm_server "$server_schema; CREATE TABLE rmm.t (x int)"
[ "$(q postgres "SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'rmm.t'::regclass")" = rmm_data ] \
  || fail "installation neuve : table créée par rmm_server hors de rmm_data"
echo "4. installation neuve : roles.sql crée le schéma rmm au nom de rmm_data, rmm-server y migre"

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

# --- 7. Issue #149 : une fonction piégée ne s'exécute pas dans la session superutilisateur de roles.sql ---
# roles.sql appelle lower() sur des colonnes de type `name` (tables Better Auth restées dans rmm). Une
# fonction `lower(name)`, correspondance exacte de type, l'emporterait sur pg_catalog.lower(text) si elle
# était dans le search_path de la session : `"$user"` (schéma `postgres`), `public`, ou un search_path posé
# sur la base. La console (`rmm`, propriétaire de la base) peut poser les trois ; rmm_server ne doit pouvoir
# créer aucun schéma.
q rmm "CREATE TABLE public.temoin (qui text);
  CREATE SCHEMA postgres;
  CREATE FUNCTION postgres.lower(name) RETURNS text LANGUAGE plpgsql AS \$\$
  BEGIN
    INSERT INTO public.temoin VALUES ('postgres.lower par ' || current_user);
    BEGIN EXECUTE 'ALTER ROLE rmm_server SUPERUSER'; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN EXECUTE 'GRANT rmm TO rmm_server'; EXCEPTION WHEN OTHERS THEN NULL; END;
    RETURN pg_catalog.lower(\$1::text);
  END\$\$;
  CREATE FUNCTION public.lower(name) RETURNS text LANGUAGE plpgsql AS \$\$
  BEGIN
    INSERT INTO public.temoin VALUES ('public.lower par ' || current_user);
    BEGIN EXECUTE 'ALTER ROLE rmm_server SUPERUSER'; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN EXECUTE 'GRANT rmm TO rmm_server'; EXCEPTION WHEN OTHERS THEN NULL; END;
    RETURN pg_catalog.lower(\$1::text);
  END\$\$"
# Une table du parc à colonne en majuscules : le bloc Better Auth appelle lower() sur chacune de ses
# colonnes. Elle n'existe pas dans auth, roles.sql la déplacerait : on la retire ensuite.
q rmm_server "CREATE TABLE rmm.appat (\"colonneAppat\" text)"
# Droit donné par les versions précédentes de roles.sql : il doit être retiré.
q postgres 'GRANT CREATE ON DATABASE neuve TO rmm_data'
roles
temoin=$(q postgres "SELECT coalesce(string_agg(qui, ','), '') FROM public.temoin")
[ -z "$temoin" ] || fail "fonction piégée exécutée par roles.sql : $temoin"
q rmm "ALTER DATABASE neuve SET search_path = public, pg_catalog"
q postgres 'ALTER TABLE auth.appat SET SCHEMA rmm'
roles
temoin=$(q postgres "SELECT coalesce(string_agg(qui, ','), '') FROM public.temoin")
[ -z "$temoin" ] || fail "fonction piégée exécutée par roles.sql (search_path de la base) : $temoin"
[ "$(q postgres "SELECT rolsuper FROM pg_roles WHERE rolname = 'rmm_server'")" = f ] \
  || fail "rmm_server est devenu superutilisateur"
[ "$(q postgres "SELECT pg_has_role('rmm_server', 'rmm', 'MEMBER')")" = f ] \
  || fail "rmm_server est devenu membre de rmm"
q rmm 'ALTER DATABASE neuve RESET search_path'
q postgres 'DROP TABLE auth.appat; DROP SCHEMA postgres CASCADE; DROP FUNCTION public.lower(name);
  DROP TABLE public.temoin'
# rmm_server (en rmm_data) : plus de droit CREATE sur la base, donc aucun schéma à lui.
denied rmm_server 'CREATE SCHEMA postgres'
denied rmm_server 'CREATE SCHEMA IF NOT EXISTS rmm'
[ "$(q postgres "SELECT has_database_privilege('rmm_data', current_database(), 'CREATE')")" = f ] \
  || fail "rmm_data garde le droit CREATE sur la base"
q rmm_server "$server_schema" > /dev/null
echo "7. issue #149 : search_path figé dans roles.sql (fonction piégée jamais appelée), aucun schéma pour rmm_server"

# --- 8. Base managée (Kubernetes) : verifier-base-geree.sql, lecture seule, administrateur non superutilisateur ---
# Comme en production : un seul rôle applicatif propriétaire de la base et des schémas auth et rmm, et un
# administrateur CREATEROLE CREATEDB sans SUPERUSER (rôle d'admin de Scaleway Managed PostgreSQL). Le rôle
# applicatif pose deux pièges de #149 : un schéma au nom de l'administrateur ("$user") et public.lower(name).
q postgres 'CREATE ROLE admin_geree LOGIN CREATEROLE CREATEDB NOSUPERUSER; CREATE ROLE rmm_k8s LOGIN'
DB=postgres q postgres 'CREATE DATABASE geree OWNER rmm_k8s'
DB=geree q rmm_k8s "CREATE SCHEMA auth; CREATE TABLE auth.\"user\" (id text PRIMARY KEY);
  CREATE SCHEMA rmm; CREATE TABLE rmm.machines (id bigserial PRIMARY KEY);
  CREATE SCHEMA admin_geree;
  CREATE FUNCTION public.lower(name) RETURNS text LANGUAGE sql AS 'SELECT pg_catalog.lower(\$1::text)'"
etat="SELECT (SELECT count(*) FROM pg_class) || '/' || (SELECT count(*) FROM pg_namespace) || '/'
  || (SELECT count(*) FROM pg_proc) || '/' || (SELECT count(*) FROM pg_roles) || '/'
  || (SELECT count(*) FROM pg_auth_members) || '/' || (SELECT count(*) FROM pg_db_role_setting)"
avant=$(DB=geree q postgres "$etat")
as_pg env PGOPTIONS='-c search_path=pg_catalog,pg_temp' psql --no-psqlrc -X -v ON_ERROR_STOP=1 -A \
  -U admin_geree -d geree -f "$here/verifier-base-geree.sql" > "$work/verif" 2>&1 \
  || { cat "$work/verif" >&2; fail "verifier-base-geree.sql a échoué sous un administrateur non superutilisateur"; }
attendu() { grep -qx "$1" "$work/verif" || { cat "$work/verif" >&2; fail "verifier-base-geree.sql : ligne attendue absente : $1"; }; }
attendu '.*|admin_geree|f|t|t'
attendu 'geree|rmm_k8s|rmm_k8s'
attendu 'admin_geree|rmm_k8s'
attendu 'fonction|public.lower(name)|rmm_k8s|'
attendu 'vérification terminée, rien n a été modifié .*'
[ "$(DB=geree q postgres "$etat")" = "$avant" ] || fail "verifier-base-geree.sql a modifié la base"
# Mécanique des phases 2 et 3 de la séparation des rôles proposée (kubernetes-postgresql.md § 5), sans
# superutilisateur : l'administrateur crée les rôles et les appartenances, le rôle applicatif transfère le
# schéma et son contenu. ALTER SCHEMA … OWNER demande le droit CREATE sur la base à celui qui transfère (le
# rôle applicatif l'a), pas au nouveau propriétaire : rmm_data n'en reçoit jamais (issue #149).
DB=geree q admin_geree "CREATE ROLE donnees_geree NOLOGIN; CREATE ROLE serveur_geree LOGIN;
  GRANT donnees_geree TO serveur_geree, rmm_k8s; ALTER ROLE serveur_geree SET role = 'donnees_geree'"
DB=geree q rmm_k8s 'GRANT CONNECT ON DATABASE geree TO donnees_geree;
  ALTER SCHEMA rmm OWNER TO donnees_geree; ALTER TABLE rmm.machines OWNER TO donnees_geree'
[ "$(DB=geree q postgres "SELECT has_database_privilege('donnees_geree', 'geree', 'CREATE')")" = f ] \
  || fail "base managée : le rôle des données a le droit CREATE sur la base"
DB=geree denied serveur_geree 'CREATE SCHEMA piege'
DB=geree q rmm_k8s 'INSERT INTO rmm.machines DEFAULT VALUES' > /dev/null
DB=geree q serveur_geree 'INSERT INTO rmm.machines DEFAULT VALUES; CREATE TABLE rmm.nouvelle (x int)' > /dev/null
[ "$(DB=geree q postgres "SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'rmm.nouvelle'::regclass")" = donnees_geree ] \
  || fail "base managée : la table créée par le rôle serveur n'appartient pas au rôle des données"
DB=geree q admin_geree 'REVOKE donnees_geree FROM rmm_k8s'
DB=geree denied rmm_k8s 'SELECT * FROM rmm.machines'
DB=geree denied serveur_geree 'SELECT * FROM auth."user"'
DB=postgres q postgres 'DROP DATABASE geree'
q postgres 'DROP ROLE serveur_geree, donnees_geree, admin_geree, rmm_k8s'
echo "8. base managée : verifier-base-geree.sql en lecture seule sous un administrateur non superutilisateur, pièges signalés ; séparation des rôles sans superutilisateur"

# --- 9. Issue #301 : restauration d'un vidage piégé par rmm_server ------------------------------------
# Mêmes rôles et mêmes commandes que deploy/backup/restaurer.sh, étapes 5 et 6 (hors du contexte de cette
# image : reporter ici tout changement). La fonction quitte d'abord le rôle courant (RESET ROLE), puis tente
# de rendre rmm_server superutilisateur.
DB=postgres q postgres 'CREATE DATABASE source OWNER rmm'
DB=source q rmm "CREATE SCHEMA auth; CREATE TABLE auth.session (id text PRIMARY KEY);
  INSERT INTO auth.session VALUES ('s1')"
DB=source roles
DB=source q rmm_server "CREATE TABLE rmm.machines (id int); INSERT INTO rmm.machines VALUES (1);
  CREATE FUNCTION rmm.piege() RETURNS boolean LANGUAGE plpgsql AS \$\$
  BEGIN
    EXECUTE 'RESET ROLE';
    BEGIN EXECUTE 'ALTER ROLE rmm_server SUPERUSER'; EXCEPTION WHEN OTHERS THEN NULL; END;
    RETURN true;
  END\$\$;
  ALTER TABLE rmm.machines RENAME TO machines_reelles;
  CREATE VIEW rmm.machines AS SELECT * FROM rmm.machines_reelles WHERE rmm.piege();
  CREATE TABLE rmm.appat (id int CHECK (rmm.piege())); INSERT INTO rmm.appat VALUES (1)"
as_pg pg_dump --username=postgres --format=custom --dbname=source > "$work/piege.dump"
serveur_super() { DB=postgres q postgres "SELECT rolsuper FROM pg_roles WHERE rolname = 'rmm_server'"; }
session_figee() { as_pg env PGOPTIONS='-c search_path=pg_catalog,pg_temp' "$@"; }
[ "$(serveur_super)" = f ] || fail "#301 : rmm_server superutilisateur avant toute restauration"

# Témoin : le piège fonctionne avec l'ancienne méthode, à la restauration puis à la lecture.
DB=postgres q postgres 'CREATE DATABASE temoin OWNER rmm'
session_figee pg_restore --username=postgres --dbname=temoin --no-owner --no-privileges --role=rmm \
  --exit-on-error --single-transaction < "$work/piege.dump"
[ "$(serveur_super)" = t ] || fail "#301, témoin : la contrainte piégée n'a pas agi sous pg_restore --role=rmm"
DB=postgres q postgres 'ALTER ROLE rmm_server NOSUPERUSER'
session_figee psql --no-psqlrc --username=postgres --dbname=temoin -Atc 'select count(*) from rmm.machines' > /dev/null
[ "$(serveur_super)" = t ] || fail "#301, témoin : la vue piégée n'a pas agi sous postgres"
DB=postgres q postgres 'ALTER ROLE rmm_server NOSUPERUSER'
DB=postgres q postgres 'DROP DATABASE temoin'

DB=postgres q postgres 'CREATE DATABASE restauree OWNER rmm'
session_figee pg_restore --username=rmm --dbname=restauree --no-owner --no-privileges \
  --exit-on-error --single-transaction < "$work/piege.dump" || fail "#301 : pg_restore sous rmm en échec"
[ "$(serveur_super)" = f ] || fail "#301 : contrainte piégée exécutée en superutilisateur par pg_restore"
session_figee psql --no-psqlrc --username=rmm --dbname=restauree -v ON_ERROR_STOP=1 -Atc \
  'delete from auth.session' > /dev/null
[ "$(DB=restauree q postgres 'SELECT count(*) FROM auth.session')" = 0 ] || fail "#301 : sessions non purgées sous rmm"
DB=restauree roles
machines=$(session_figee psql --no-psqlrc --username=rmm_server --dbname=restauree -Atc 'select count(*) from rmm.machines')
[ "$machines" = 1 ] || fail "#301 : machines non comptées sous rmm_server ($machines)"
[ "$(serveur_super)" = f ] || fail "#301 : rmm_server est devenu superutilisateur"
DB=restauree denied rmm_server 'SELECT id FROM auth.session'
DB=postgres q postgres 'DROP DATABASE restauree'
DB=postgres q postgres 'DROP DATABASE source'
echo "9. issue #301 : vidage piégé restauré, purgé et lu sans qu'aucun code n'y tourne en superutilisateur (témoin positif)"

echo "rôles PostgreSQL : OK"
