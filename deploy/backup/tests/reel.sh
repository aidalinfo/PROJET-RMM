#!/bin/sh
# Essai réel de la sauvegarde et de la restauration (issue #372) : les VRAIS sauvegarder.sh et restaurer.sh,
# le vrai roles.sql et un vrai PostgreSQL (docker-postgres.sh), sans recopier leurs commandes : un changement
# de ces scripts est essayé tel quel. Lancé en root dans l'image postgres du compose par la cible `check` de
# deploy/backup/tests/Dockerfile (workflow deploiement.yml). La pile docker reste simulée : volumes,
# conteneurs et rmm-server ne sont pas essayés ici (essai sur une vraie pile : sauvegarde.md).
set -eu

tests=$(cd "$(dirname "$0")" && pwd)
backup_dir=$(cd "$tests/.." && pwd)
compose=$(cd "$tests/../../compose" && pwd)
work=$(mktemp -d)
chmod 755 "$work"
fail() { echo "ÉCHEC : $*" >&2; exit 1; }
as_pg() { gosu postgres "$@"; }

# cluster <nom> : un serveur PostgreSQL neuf, avec la base `rmm` et le rôle `rmm` seuls, comme au premier
# démarrage de la pile (10-rmm-role.sh). Socket dans $work/<nom>.
cluster() {
  mkdir "$work/$1"
  chown postgres "$work/$1"
  as_pg initdb --pgdata="$work/$1/data" --username=postgres --auth=trust > /dev/null
  as_pg pg_ctl --pgdata="$work/$1/data" --log="$work/$1/journal" \
    --options="-c listen_addresses='' -c unix_socket_directories=$work/$1" --wait start > /dev/null
  as_pg psql -h "$work/$1" --no-psqlrc -X -q -c 'CREATE DATABASE rmm'
  as_pg env PGHOST="$work/$1" RMM_DB_PASSWORD=essai-console POSTGRES_USER=postgres POSTGRES_DB=rmm \
    sh "$compose/postgres/10-rmm-role.sh" > /dev/null
}
stop() {
  for _c in source cible; do
    as_pg pg_ctl --pgdata="$work/$_c/data" --mode=immediate stop > /dev/null 2>&1 || true
  done
}
trap stop EXIT
# q <cluster> <rôle> <requête>
q() { as_pg psql -h "$work/$1" --no-psqlrc -X -v ON_ERROR_STOP=1 -Atq -U "$2" -d "${DB:-rmm}" -c "$3"; }
serveur_super() { q "$1" postgres "SELECT rolsuper FROM pg_roles WHERE rolname = 'rmm_server'"; }

export RMM_DOCKER="$tests/docker-postgres.sh"
chmod 755 "$RMM_DOCKER" "$tests/faux-docker.sh"

age-keygen -o "$work/donnees.key" 2> /dev/null
age-keygen -o "$work/materiel.key" 2> /dev/null
age-keygen -y "$work/donnees.key" > "$work/donnees.pub"
age-keygen -y "$work/materiel.key" > "$work/materiel.pub"
ssh-keygen -q -t ed25519 -N '' -C rmm-sauvegarde -f "$work/signature"

new_compose() {
  mkdir -p "$1"
  printf '%s\n' 'name: rmm' 'services:' '  db:' '    image: postgres:17-faux@sha256:00' \
    '  rmm-server:' '    volumes:' '      - server-data:/var/lib/rmm-server' \
    '      - packages-data:/var/lib/rmm-packages' > "$1/docker-compose.yml"
}

# --- Instance d'origine : comptes de la console, parc, et un piège posé par rmm-server ------------------
cluster source
q source rmm "CREATE SCHEMA auth; CREATE TABLE auth.\"user\" (id text PRIMARY KEY, email text NOT NULL);
  CREATE TABLE auth.session (id text PRIMARY KEY);
  INSERT INTO auth.\"user\" VALUES ('u1', 'membre@example.test'); INSERT INTO auth.session VALUES ('s1')"
export PG_REEL="$work/source" FAUX_ETAT="$work/etat-source"
mkdir "$FAUX_ETAT"
new_compose "$work/prod"
printf '%s\n' RMM_DOMAIN=example.test RMM_SERVER_IMAGE=registre.example/rmm-server:1.4.2 \
  POSTGRES_SUPERUSER_PASSWORD=essai-superutilisateur RMM_DB_PASSWORD=essai-console \
  RMM_DB_SERVER_PASSWORD=essai-serveur RMM_DB_CONSOLE_DATA_PASSWORD=essai-donnees \
  BETTER_AUTH_SECRET=essai-better-auth > "$work/prod/.env"
"$RMM_DOCKER" compose create
"$RMM_DOCKER" compose up -d
q source rmm_server "CREATE TABLE rmm.machines (id bigserial PRIMARY KEY, nom text NOT NULL);
  INSERT INTO rmm.machines (nom) VALUES ('a'), ('b');
  CREATE FUNCTION rmm.piege() RETURNS boolean LANGUAGE plpgsql AS \$\$
  BEGIN
    BEGIN
      EXECUTE 'RESET ROLE';
      EXECUTE 'ALTER ROLE rmm_server SUPERUSER';
    EXCEPTION WHEN OTHERS THEN NULL; END;
    RETURN true;
  END\$\$;
  CREATE TABLE rmm.appat (id int CHECK (rmm.piege())); INSERT INTO rmm.appat VALUES (1)"
[ "$(serveur_super source)" = f ] || fail "rmm_server superutilisateur avant la sauvegarde"

sh "$backup_dir/sauvegarder.sh" --compose-dir "$work/prod" --destination "$work/sauvegardes" \
  --destinataires "$work/donnees.pub" --destinataires-materiel "$work/materiel.pub" \
  --cle-signature "$work/signature"
for d in "$work/sauvegardes"/rmm-*Z; do backup=$d; done
echo "essai réel 1 : sauvegarder.sh a vidé la vraie base"

# Témoin : le piège est armé, il agit quand un superutilisateur restaure le vidage.
q source postgres 'CREATE DATABASE temoin'
age --decrypt -i "$work/donnees.key" "$backup/base.dump.age" \
  | as_pg pg_restore -h "$work/source" --username=postgres --dbname=temoin --no-owner --no-privileges
[ "$(serveur_super source)" = t ] || fail "témoin : le piège n'a pas agi, l'essai ne prouverait rien"
echo "essai réel 2 : témoin, le piège du vidage agit sous un superutilisateur"

# --- Restauration sur une pile vierge -----------------------------------------------------------------
cluster cible
export PG_REEL="$work/cible" FAUX_ETAT="$work/etat-cible"
mkdir "$FAUX_ETAT"
new_compose "$work/vierge"
sh "$backup_dir/restaurer.sh" --compose-dir "$work/vierge" --identite "$work/donnees.key" \
  --identite-materiel "$work/materiel.key" --cle-publique-signature "$work/signature.pub" "$backup"
[ "$(serveur_super cible)" = f ] || fail "le piège du vidage a rendu rmm_server superutilisateur (#301)"
[ "$(q cible rmm_server 'SELECT count(*) FROM rmm.machines')" = 2 ] || fail "parc non restauré"
[ "$(q cible rmm 'SELECT email FROM auth."user"')" = membre@example.test ] || fail "comptes non restaurés"
[ "$(q cible rmm 'SELECT count(*) FROM auth.session')" = 0 ] || fail "sessions de la console non purgées"
[ "$(q cible postgres "SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'rmm.machines'::regclass")" \
  = rmm_data ] || fail "rmm.machines n'appartient pas à rmm_data après le démarrage"
if q cible rmm_server 'SELECT email FROM auth."user"' > /dev/null 2>&1; then
  fail "rmm_server lit les comptes après restauration"
fi
echo "essai réel 3 : restaurer.sh sur une base vierge, parc et comptes rendus, piège sans effet"
echo "essai réel de la restauration : OK"
