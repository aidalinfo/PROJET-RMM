#!/bin/sh
# Faux `docker` de l'essai réel (reel.sh, issue #372) : les commandes adressées au conteneur `db` s'exécutent
# VRAIMENT, sous `postgres`, sur le serveur PostgreSQL désigné par $PG_REEL (répertoire de sa socket), et
# db-roles applique le vrai roles.sql. Tout le reste (volumes, conteneurs, rmm-server) va à faux-docker.sh.
# Aucune commande de sauvegarder.sh ni de restaurer.sh n'est recopiée ici.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
socket=${PG_REEL:?PG_REEL manquant}

roles() {
  gosu postgres env PGHOST="$socket" RMM_DB_PASSWORD=essai-console RMM_DB_SERVER_PASSWORD=essai-serveur \
    RMM_DB_CONSOLE_DATA_PASSWORD=essai-donnees psql --no-psqlrc -X -v ON_ERROR_STOP=1 -q -U postgres -d rmm \
    -f "$here/../../compose/postgres/roles.sql" > /dev/null
}

# db_exec <arguments de `compose exec -T`> : [--env VAR=VALEUR] db commande…
db_exec() {
  _env=LC_MESSAGES=C
  if [ "$1" = --env ]; then
    _env=$2
    shift 2
  fi
  shift # db
  exec gosu postgres env PGHOST="$socket" "$_env" "$@"
}

case "$*" in
  "compose exec -T db "* | "compose exec -T --env "*" db "*)
    printf '%s\n' "$*" >> "$FAUX_ETAT/journal"
    shift 3
    db_exec "$@"
    ;;
  "compose run --rm --no-deps -T db-roles")
    printf '%s\n' "$*" >> "$FAUX_ETAT/journal"
    roles
    exit 0
    ;;
  "compose up -d") roles ;;
esac
exec "$here/faux-docker.sh" "$@"
