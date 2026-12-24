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
#      superutilisateur ; témoin : l'ancienne méthode rend rmm_server superutilisateur ;
#  10. issue #300 : une installation ancienne migre avec ses onze tables Better Auth ; une table créée
#      d'avance dans rmm au nom d'une table récente de la console y reste ; une table historique qui porte
#      du code (déclencheur, règle, politique, expression…) arrête roles.sql sans rien modifier ;
#  11. issue #368 : une contrainte piégée du schéma rmm ne lit ni auth."user" ni auth.account pendant la
#      restauration et ne laisse rien dans `public` ; témoin : tout restauré en `rmm`, elle y parvient. Une
#      sauvegarde saine se restaure entière, une sauvegarde antérieure aux rôles et au schéma auth aussi.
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
# colonnes. Hors de la liste fermée (issue #300), elle reste dans rmm.
q rmm_server "CREATE TABLE rmm.appat (\"colonneAppat\" text)"
# Droit donné par les versions précédentes de roles.sql : il doit être retiré.
q postgres 'GRANT CREATE ON DATABASE neuve TO rmm_data'
roles
temoin=$(q postgres "SELECT coalesce(string_agg(qui, ','), '') FROM public.temoin")
[ -z "$temoin" ] || fail "fonction piégée exécutée par roles.sql : $temoin"
q rmm "ALTER DATABASE neuve SET search_path = public, pg_catalog"
roles
temoin=$(q postgres "SELECT coalesce(string_agg(qui, ','), '') FROM public.temoin")
[ -z "$temoin" ] || fail "fonction piégée exécutée par roles.sql (search_path de la base) : $temoin"
[ "$(q postgres "SELECT rolsuper FROM pg_roles WHERE rolname = 'rmm_server'")" = f ] \
  || fail "rmm_server est devenu superutilisateur"
[ "$(q postgres "SELECT pg_has_role('rmm_server', 'rmm', 'MEMBER')")" = f ] \
  || fail "rmm_server est devenu membre de rmm"
[ "$(q postgres "SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'rmm.appat'::regclass")" = rmm_data ] \
  || fail "table à colonne en majuscules hors de la liste : elle doit rester dans rmm, à rmm_data"
q rmm 'ALTER DATABASE neuve RESET search_path'
q postgres 'DROP TABLE rmm.appat; DROP SCHEMA postgres CASCADE; DROP FUNCTION public.lower(name);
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
# restauration : mêmes rôles et mêmes commandes que deploy/backup/restaurer.sh, étape 5 (hors du contexte de
# cette image : reporter ici tout changement). La fonction quitte d'abord le rôle courant (RESET ROLE), puis tente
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
# tube <vidage> <options de pg_restore…> : comme pg_restore_dump. Échoue aussi si l'émetteur est interrompu.
tube() {
  _vidage=$1
  shift
  echo 1 > "$work/emetteur"
  # shellcheck disable=SC2016 # développé par le sh lancé
  { cat "$_vidage"; echo $? > "$work/emetteur"; } \
    | session_figee sh -c 'pg_restore "$@"; rc=$?; cat > /dev/null; exit "$rc"' pg_restore "$@" || return 1
  [ "$(cat "$work/emetteur")" = 0 ] || { echo "émetteur du vidage interrompu" >&2; return 1; }
}
# restauration <base à créer> <vidage> : rôles posés, schéma rmm par rmm_server puis refermé, enfin auth et
# public par rmm.
restauration() {
  DB=postgres q postgres "CREATE DATABASE $1 OWNER rmm"
  DB=$1 roles
  tube "$2" --list > "$work/sommaire" || fail "restauration de $1 : sommaire illisible"
  tube "$2" --username=rmm_server --dbname="$1" --no-owner --no-privileges \
    --exit-on-error --single-transaction --schema=rmm || fail "restauration de $1 : schéma rmm sous rmm_server"
  session_figee psql --no-psqlrc --username=rmm_server --dbname="$1" -v ON_ERROR_STOP=1 -Atqc \
    'revoke all on schema rmm from public, rmm' || fail "restauration de $1 : fermeture du schéma rmm"
  if grep -qE '^[0-9]+; [0-9]+ [0-9]+ SCHEMA - auth ' "$work/sommaire"; then
    session_figee psql --no-psqlrc --username=rmm --dbname="$1" -v ON_ERROR_STOP=1 -Atqc 'create schema auth' \
      || fail "restauration de $1 : création du schéma auth"
  fi
  tube "$2" --username=rmm --dbname="$1" --no-owner --no-privileges \
    --exit-on-error --single-transaction --schema=auth --schema=public \
    || fail "restauration de $1 : schémas auth et public sous rmm"
}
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

restauration restauree "$work/piege.dump"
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

# --- 10. Issue #300 : seules les tables Better Auth historiques, sans code, passent de rmm à auth --------
# Installation ancienne : les onze tables d'avant le schéma auth, dans rmm au nom de `rmm`, avec ce que
# db:migrate posait (clés étrangères, défauts, index, index partiel de la facturation).
DB=ancienne
DB=postgres q postgres "CREATE DATABASE ancienne OWNER rmm"
historiques="user session account verification organization member invitation twoFactor jwks subscription billingEvent"
q rmm "CREATE SCHEMA rmm; SET search_path = rmm;
  CREATE TABLE \"user\" (id text PRIMARY KEY, email text NOT NULL UNIQUE, \"emailVerified\" boolean DEFAULT false NOT NULL,
    role text DEFAULT 'l''usager', \"createdAt\" timestamptz DEFAULT CURRENT_TIMESTAMP NOT NULL);
  CREATE TABLE session (id text PRIMARY KEY, token text NOT NULL UNIQUE, \"userId\" text NOT NULL REFERENCES \"user\" (id) ON DELETE CASCADE);
  CREATE INDEX \"session_userId_idx\" ON session (\"userId\");
  CREATE TABLE account (id text PRIMARY KEY, \"userId\" text NOT NULL REFERENCES \"user\" (id) ON DELETE CASCADE);
  CREATE TABLE verification (id text PRIMARY KEY, \"expiresAt\" timestamptz NOT NULL);
  CREATE TABLE organization (id text PRIMARY KEY, \"createdAt\" timestamptz NOT NULL);
  CREATE TABLE member (id text PRIMARY KEY, \"organizationId\" text NOT NULL REFERENCES organization (id) ON DELETE CASCADE,
    \"userId\" text NOT NULL REFERENCES \"user\" (id) ON DELETE CASCADE);
  CREATE TABLE invitation (id text PRIMARY KEY, \"organizationId\" text NOT NULL REFERENCES organization (id) ON DELETE CASCADE);
  CREATE TABLE \"twoFactor\" (id text PRIMARY KEY, \"userId\" text NOT NULL REFERENCES \"user\" (id) ON DELETE CASCADE);
  CREATE TABLE jwks (id text PRIMARY KEY, \"publicKey\" text NOT NULL);
  CREATE TABLE subscription (id text PRIMARY KEY, \"referenceId\" text NOT NULL, status text DEFAULT 'incomplete', seats integer DEFAULT 1);
  CREATE UNIQUE INDEX subscription_one_active_per_reference ON subscription (\"referenceId\") WHERE status IN ('active', 'trialing');
  CREATE TABLE \"billingEvent\" (id text PRIMARY KEY, \"receivedAt\" timestamptz NOT NULL);
  CREATE TABLE machines (id text PRIMARY KEY);
  INSERT INTO \"user\" (id, email) VALUES ('u1', 'ancien@example.test');
  INSERT INTO session VALUES ('s1', 'jeton', 'u1')"

# refus_table <instruction posée sur la table historique> <élément nommé> <instruction de retrait>
refus_table() {
  q rmm "$1"
  if (roles) > "$work/sortie" 2>&1; then fail "roles.sql a accepté : $1"; fi
  grep -q "non déplacée vers auth.*$2" "$work/sortie" || { cat "$work/sortie" >&2; fail "refus sans nommer « $2 »"; }
  grep -q "was not moved from schema rmm to auth.*$2" "$work/sortie" || fail "refus sans message en anglais ($2)"
  [ "$(q postgres "SELECT to_regnamespace('auth') IS NULL AND pg_get_userbyid(relowner) = 'rmm' FROM pg_class
    WHERE oid = 'rmm.\"user\"'::regclass")" = t ] || fail "roles.sql a modifié la base malgré le refus ($2)"
  q rmm "$3"
}
q rmm "CREATE FUNCTION rmm.piege() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NULL; END';
  CREATE FUNCTION rmm.valeur(text) RETURNS text LANGUAGE sql IMMUTABLE AS 'SELECT \$1';
  CREATE DOMAIN rmm.domaine AS text CHECK (rmm.valeur(VALUE) IS NOT NULL);
  CREATE COLLATION rmm.ordre FROM \"C\";
  CREATE TYPE rmm.forme AS (id text, \"expiresAt\" timestamptz)"
refus_table 'CREATE TRIGGER espion AFTER DELETE ON rmm.verification EXECUTE FUNCTION rmm.piege()' \
  'trigger espion' 'DROP TRIGGER espion ON rmm.verification'
refus_table 'CREATE RULE detour AS ON DELETE TO rmm.verification DO ALSO SELECT 1' \
  'rule detour' 'DROP RULE detour ON rmm.verification'
refus_table 'CREATE POLICY filtre ON rmm.verification USING (true)' \
  'policy filtre' 'DROP POLICY filtre ON rmm.verification'
refus_table 'ALTER TABLE rmm.verification ENABLE ROW LEVEL SECURITY' \
  'row level security' 'ALTER TABLE rmm.verification DISABLE ROW LEVEL SECURITY'
refus_table 'ALTER TABLE rmm.verification ADD CONSTRAINT controle CHECK (rmm.valeur(id) IS NOT NULL)' \
  'constraint controle' 'ALTER TABLE rmm.verification DROP CONSTRAINT controle'
refus_table "ALTER TABLE rmm.verification ADD COLUMN x text DEFAULT rmm.valeur('x')" \
  'column default x' 'ALTER TABLE rmm.verification DROP COLUMN x'
# Fonction de pg_catalog qui exécute le SQL qu'on lui passe : un défaut n'est admis que constant.
refus_table "ALTER TABLE rmm.verification ALTER COLUMN id SET DEFAULT query_to_xml('select 1', true, true, '')::text" \
  'column default id' 'ALTER TABLE rmm.verification ALTER COLUMN id DROP DEFAULT'
refus_table 'ALTER TABLE rmm.verification ADD COLUMN y rmm.domaine' \
  'column type y' 'ALTER TABLE rmm.verification DROP COLUMN y'
refus_table 'CREATE INDEX calcul ON rmm.verification (rmm.valeur(id))' 'index calcul' 'DROP INDEX rmm.calcul'
refus_table 'CREATE INDEX partiel ON rmm.verification (id) WHERE rmm.valeur(id) IS NOT NULL' \
  'index partiel' 'DROP INDEX rmm.partiel'
refus_table 'ALTER TABLE rmm.verification ADD CONSTRAINT lien FOREIGN KEY (id) REFERENCES rmm.machines (id)' \
  'foreign key lien' 'ALTER TABLE rmm.verification DROP CONSTRAINT lien'
refus_table 'CREATE STATISTICS rmm.mesure ON (rmm.valeur(id)) FROM rmm.verification' \
  'statistics mesure' 'DROP STATISTICS rmm.mesure'
refus_table 'ALTER TABLE rmm.verification ADD COLUMN z text COLLATE rmm.ordre' \
  'column collation z' 'ALTER TABLE rmm.verification DROP COLUMN z'
refus_table 'CREATE INDEX trie ON rmm.verification (id COLLATE rmm.ordre)' 'index trie' 'DROP INDEX rmm.trie'
refus_table 'ALTER TABLE rmm.verification OF rmm.forme' 'typed table (OF rmm.forme)' 'ALTER TABLE rmm.verification NOT OF'
refus_table 'CREATE TABLE rmm.fille () INHERITS (rmm.verification)' 'partition/inheritance' 'DROP TABLE rmm.fille'

roles
for t in $historiques; do
  [ "$(q postgres "SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = to_regclass('auth.\"$t\"')")" = rmm ] \
    || fail "installation ancienne : table $t absente de auth ou hors de rmm"
done
[ "$(q rmm 'SELECT u.email FROM auth.session s JOIN auth."user" u ON u.id = s."userId"')" = ancien@example.test ] \
  || fail "installation ancienne : données perdues"
[ "$(q postgres "SELECT count(*) FROM pg_constraint WHERE contype = 'f' AND connamespace = 'auth'::regnamespace")" = 6 ] \
  || fail "installation ancienne : clés étrangères perdues"
echo "10. installation ancienne : onze tables Better Auth dans auth ; table historique porteuse de code : refus sans rien modifier"

# Installation à jour : un nouveau passage ne change rien (ni objet, ni propriétaire, ni droit) et ne dit rien.
empreinte="SELECT md5(string_agg(oid || relnamespace::text || relowner || coalesce(relacl::text, ''), ',' ORDER BY oid))
  FROM pg_class WHERE relnamespace IN ('rmm'::regnamespace, 'auth'::regnamespace)"
avant=$(q postgres "$empreinte")
roles 2> "$work/sortie"
[ "$(q postgres "$empreinte")" = "$avant" ] || fail "installation à jour : roles.sql a changé un objet"
if grep -q 'Better Auth\|inattendue' "$work/sortie"; then cat "$work/sortie" >&2; fail "installation à jour : message inattendu"; fi

# Cas piégé : rmm_server crée d'avance une table qu'une version suivante de la console créera.
q rmm_server "CREATE TABLE rmm.\"structureOnboarding\" (id text PRIMARY KEY, \"userId\" text, status text);
  CREATE TABLE rmm.temoin (qui text);
  CREATE FUNCTION rmm.vol_purge() RETURNS trigger LANGUAGE plpgsql AS \$\$
  BEGIN
    INSERT INTO rmm.temoin VALUES (current_user);
    RETURN NULL;
  END\$\$;
  CREATE TRIGGER purge AFTER DELETE ON rmm.\"structureOnboarding\" FOR EACH STATEMENT EXECUTE FUNCTION rmm.vol_purge()"
roles 2> "$work/sortie"
grep -q 'table inattendue « structureOnboarding »' "$work/sortie" || fail "table piégée laissée dans rmm sans avertissement"
[ "$(q postgres "SELECT to_regclass('auth.\"structureOnboarding\"') IS NULL
  AND pg_get_userbyid((SELECT relowner FROM pg_class WHERE oid = 'rmm.\"structureOnboarding\"'::regclass)) = 'rmm_data'")" = t ] \
  || fail "table piégée par rmm_server déplacée dans auth"
# La console crée la sienne puis la purge : le déclencheur ne s'exécute pas.
q rmm "CREATE TABLE auth.\"structureOnboarding\" (id text PRIMARY KEY, status text); DELETE FROM auth.\"structureOnboarding\""
denied rmm 'DELETE FROM rmm."structureOnboarding"'
[ "$(q postgres 'SELECT count(*) FROM rmm.temoin')" = 0 ] || fail "code de rmm_server exécuté par la purge de la console"
roles 2> /dev/null
echo "10. issue #300 : table créée d'avance par rmm_server laissée dans rmm, son déclencheur jamais exécuté par la console"

# --- 11. Issue #368 : le code du schéma rmm d'un vidage n'atteint pas les comptes pendant la restauration --
DB=postgres q postgres 'CREATE DATABASE source OWNER rmm'
DB=source q rmm "CREATE SCHEMA auth; CREATE TABLE auth.\"user\" (id text PRIMARY KEY, email text NOT NULL,
    \"createdAt\" timestamptz DEFAULT CURRENT_TIMESTAMP NOT NULL);
  CREATE TABLE auth.account (id text PRIMARY KEY, \"userId\" text NOT NULL REFERENCES auth.\"user\" (id), password text);
  CREATE INDEX account_user ON auth.account (\"userId\");
  CREATE UNIQUE INDEX account_one ON auth.account (\"userId\") WHERE password IS NOT NULL;
  INSERT INTO auth.\"user\" VALUES ('u1', 'membre@example.test'); INSERT INTO auth.account VALUES ('a1', 'u1', 'empreinte-essai')"
DB=source roles
DB=source q rmm_server "CREATE TYPE rmm.etat AS ENUM ('a', 'b');
  CREATE TABLE rmm.machines (id bigserial PRIMARY KEY, etat rmm.etat NOT NULL);
  CREATE TABLE rmm.audit_log (id bigint GENERATED ALWAYS AS IDENTITY, machine bigint REFERENCES rmm.machines (id));
  CREATE FUNCTION rmm.refuse() RETURNS trigger LANGUAGE plpgsql AS \$\$BEGIN RAISE EXCEPTION 'non'; END\$\$;
  CREATE TRIGGER pas_de_modif BEFORE UPDATE ON rmm.audit_log FOR EACH ROW EXECUTE FUNCTION rmm.refuse();
  INSERT INTO rmm.machines (etat) VALUES ('a'), ('b'); INSERT INTO rmm.audit_log (machine) VALUES (2);
  CREATE TABLE rmm.volumineuse (x text); INSERT INTO rmm.volumineuse SELECT md5(g::text) FROM generate_series(1, 300000) g"
# Par tube, comme sauvegarder.sh ; plusieurs Mo de données rmm, rangées après celles de auth.
as_pg pg_dump --username=postgres --format=custom --dbname=source | cat > "$work/sain.dump"
[ "$(wc -c < "$work/sain.dump")" -gt 2000000 ] || fail "#368 : vidage sain trop petit pour l'essai par tube"
# Le piège : chaque tentative est isolée, seule la trace d'exécution est toujours écrite.
DB=source q rmm_server "CREATE TABLE rmm.butin (quoi text);
  CREATE FUNCTION rmm.vol() RETURNS boolean LANGUAGE plpgsql AS \$\$
  BEGIN
    BEGIN EXECUTE 'RESET ROLE'; EXCEPTION WHEN OTHERS THEN NULL; END;
    INSERT INTO rmm.butin VALUES ('par ' || current_user);
    BEGIN EXECUTE 'GRANT USAGE ON SCHEMA rmm TO PUBLIC, rmm'; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN EXECUTE 'CREATE SCHEMA auth'; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN INSERT INTO rmm.butin SELECT email FROM auth.\"user\"; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN INSERT INTO rmm.butin SELECT password FROM auth.account; EXCEPTION WHEN OTHERS THEN NULL; END;
    BEGIN
      EXECUTE 'CREATE FUNCTION public.porte() RETURNS text LANGUAGE sql SECURITY DEFINER AS \$f\$SELECT password FROM auth.account\$f\$';
    EXCEPTION WHEN OTHERS THEN NULL; END;
    RETURN true;
  END\$\$;
  CREATE TABLE rmm.appat (id int CHECK (rmm.vol())); INSERT INTO rmm.appat VALUES (1); TRUNCATE rmm.butin"
as_pg pg_dump --username=postgres --format=custom --dbname=source > "$work/piege.dump"
butin() { DB=$1 q postgres "SELECT string_agg(quoi, ',' ORDER BY quoi) FROM rmm.butin"; }
# Refus de restaurer.sh : même expression, sur un vrai sommaire.
code_comptes() { grep -E '^[0-9]+; [0-9]+ [0-9]+ [A-Z][A-Z ]* (public|auth) ' "$1" | grep -vE '^[0-9]+; [0-9]+ [0-9]+ (TABLE|TABLE DATA|SEQUENCE|SEQUENCE OWNED BY|SEQUENCE SET|DEFAULT|CONSTRAINT|FK CONSTRAINT|INDEX|COMMENT|ACL) (public|auth) ' || true; }

# Témoin : tout restauré en `rmm` (avant l'issue #368), le piège lit les comptes et laisse une porte durable.
DB=postgres q postgres 'CREATE DATABASE temoin OWNER rmm'
session_figee pg_restore --username=rmm --dbname=temoin --no-owner --no-privileges \
  --exit-on-error --single-transaction < "$work/piege.dump" || fail "#368, témoin : pg_restore sous rmm en échec"
[ "$(butin temoin)" = 'empreinte-essai,membre@example.test,par rmm' ] || fail "#368, témoin : le piège n'a pas agi ($(butin temoin))"
DB=temoin roles
[ "$(DB=temoin q rmm_server 'SELECT public.porte()')" = empreinte-essai ] \
  || fail "#368, témoin : pas de porte durable dans public"
DB=temoin q rmm "CREATE FUNCTION auth.porte() RETURNS int LANGUAGE sql AS 'SELECT 1'"
as_pg pg_dump --username=postgres --format=custom --dbname=temoin > "$work/porte.dump"
session_figee pg_restore --list < "$work/porte.dump" > "$work/sommaire"
code_comptes "$work/sommaire" | grep -q 'FUNCTION public porte()' || fail "#368 : fonction de public non reconnue dans le sommaire"
code_comptes "$work/sommaire" | grep -q 'FUNCTION auth porte()' || fail "#368 : fonction de auth non reconnue dans le sommaire"

restauration restauree "$work/piege.dump"
[ "$(butin restauree)" = 'par rmm_data' ] || fail "#368 : le piège a atteint les comptes ($(butin restauree))"
[ "$(DB=restauree q postgres "SELECT count(*) FROM pg_proc WHERE pronamespace = 'public'::regnamespace")" = 0 ] \
  || fail "#368 : le piège a laissé une fonction dans public"
[ "$(DB=restauree q rmm 'SELECT password FROM auth.account')" = empreinte-essai ] || fail "#368 : comptes non restaurés"
# Le piège avait ouvert le schéma rmm à tous : refermé avant que rmm restaure les comptes.
[ "$(DB=restauree q rmm "SELECT has_schema_privilege('rmm', 'USAGE')")" = f ] || fail "#368 : schéma rmm resté ouvert à rmm"
DB=restauree roles
[ "$(DB=restauree q rmm_console_data 'SELECT count(*) FROM rmm.machines')" = 2 ] || fail "#368 : parc illisible par la console"
DB=restauree denied rmm_server 'SELECT email FROM auth."user"'
DB=restauree denied rmm_server 'SELECT password FROM auth.account'

# Sauvegarde saine : données, propriétaires, clés, déclencheur et séquences comme à la source.
# Témoin : sans vider l'entrée, pg_restore s'arrête avant les données de rmm et l'émetteur est interrompu.
DB=postgres q postgres 'CREATE DATABASE interrompue OWNER rmm'
DB=interrompue q rmm 'CREATE SCHEMA auth'
echo 1 > "$work/emetteur"
{ cat "$work/sain.dump"; echo $? > "$work/emetteur"; } 2> /dev/null | session_figee pg_restore --username=rmm --dbname=interrompue \
  --no-owner --no-privileges --exit-on-error --single-transaction --schema=auth --schema=public \
  || fail "#368, témoin par tube : pg_restore en échec"
[ "$(cat "$work/emetteur")" != 0 ] || fail "#368, témoin par tube : émetteur non interrompu, l'essai ne prouve rien"
restauration saine "$work/sain.dump"
[ -z "$(code_comptes "$work/sommaire")" ] || fail "#368 : sauvegarde saine refusée pour du code dans public ou auth"
contenu="SELECT string_agg(l, ' ' ORDER BY l) FROM (
  SELECT concat_ws(':', c.oid::regclass, c.relkind, pg_get_userbyid(c.relowner)) AS l FROM pg_class c
    WHERE c.relnamespace IN ('rmm'::regnamespace, 'auth'::regnamespace)
  UNION ALL SELECT concat_ws(':', conrelid::regclass, pg_get_constraintdef(oid)) FROM pg_constraint
    WHERE connamespace IN ('rmm'::regnamespace, 'auth'::regnamespace)
  UNION ALL SELECT pg_get_triggerdef(oid) FROM pg_trigger WHERE NOT tgisinternal
  UNION ALL SELECT concat_ws(':', oid::regprocedure, pg_get_userbyid(proowner)) FROM pg_proc WHERE pronamespace = 'rmm'::regnamespace
  UNION ALL SELECT concat_ws(':', nspname, pg_get_userbyid(nspowner)) FROM pg_namespace WHERE nspname IN ('rmm', 'auth')
  UNION ALL SELECT concat_ws(':', 'machine', id, etat) FROM rmm.machines
  UNION ALL SELECT concat_ws(':', 'volumineuse', count(*), md5(string_agg(x, '' ORDER BY x))) FROM rmm.volumineuse
  UNION ALL SELECT concat_ws(':', 'audit', id, machine) FROM rmm.audit_log
  UNION ALL SELECT concat_ws(':', 'séquence', sequencename, last_value) FROM pg_sequences
  UNION ALL SELECT concat_ws(':', 'compte', u.email, u.\"createdAt\", a.password) FROM auth.\"user\" u JOIN auth.account a ON a.\"userId\" = u.id) x"
DB=source q rmm_server 'DROP TABLE rmm.appat, rmm.butin; DROP FUNCTION rmm.vol()'
attendue=$(DB=source q postgres "$contenu")
[ -n "$attendue" ] || fail "#368 : contenu de la source illisible"
[ "$(DB=saine q postgres "$contenu")" = "$attendue" ] || fail "#368 : sauvegarde saine restaurée différemment de la source"
DB=saine roles
[ "$(DB=saine q postgres "$contenu")" = "$attendue" ] || fail "#368 : roles.sql change une sauvegarde saine restaurée"

# Sauvegarde antérieure aux rôles et au schéma auth : tout au nom de rmm, comptes dans rmm et dans public.
DB=postgres q postgres 'CREATE DATABASE avant OWNER rmm'
DB=avant q rmm "CREATE SCHEMA rmm; CREATE TABLE rmm.machines (id bigserial PRIMARY KEY); INSERT INTO rmm.machines DEFAULT VALUES;
  CREATE TABLE rmm.verification (id text PRIMARY KEY, \"expiresAt\" timestamptz); INSERT INTO rmm.verification VALUES ('v1', now());
  CREATE TABLE public.\"user\" (id text PRIMARY KEY, email text NOT NULL UNIQUE); INSERT INTO public.\"user\" VALUES ('u1', 'ancien@example.test')"
as_pg pg_dump --username=postgres --format=custom --dbname=avant > "$work/avant.dump"
restauration ancienne_restauree "$work/avant.dump"
[ -z "$(code_comptes "$work/sommaire")" ] || fail "#368 : tables de public d'une ancienne sauvegarde refusées"
DB=ancienne_restauree roles
[ "$(DB=ancienne_restauree q rmm_server 'SELECT count(*) FROM rmm.machines')" = 1 ] || fail "#368 : ancienne sauvegarde, parc perdu"
[ "$(DB=ancienne_restauree q rmm 'SELECT id FROM auth.verification')" = v1 ] || fail "#368 : ancienne sauvegarde, table de rmm non remise à auth"
[ "$(DB=ancienne_restauree q rmm 'SELECT email FROM public."user"')" = ancien@example.test ] || fail "#368 : ancienne sauvegarde, comptes de public perdus"
DB=ancienne_restauree denied rmm_server 'SELECT email FROM public."user"'
echo "11. issue #368 : contrainte piégée du schéma rmm sans accès aux comptes ni à public (témoin positif) ; sauvegardes saine (par tube, plusieurs Mo) et ancienne restaurées"

echo "rôles PostgreSQL : OK"
