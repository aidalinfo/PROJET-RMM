#!/bin/sh
# Service `db-roles` de docker-compose.yml : applique roles.sql en superutilisateur, à chaque
# `docker compose up`, avant rmm-server et la console (issue #22). Idempotent.
#
# Environnement : PGHOST, PGUSER, PGDATABASE, PGPASSWORD (superutilisateur), RMM_DB_PASSWORD,
# RMM_DB_SERVER_PASSWORD, RMM_DB_CONSOLE_DATA_PASSWORD. Rien n'est passé en argument (S11).
set -eu
: "${PGPASSWORD:?POSTGRES_SUPERUSER_PASSWORD manquant}"
: "${RMM_DB_PASSWORD:?RMM_DB_PASSWORD manquant}"
: "${RMM_DB_SERVER_PASSWORD:?RMM_DB_SERVER_PASSWORD manquant : lancer ./generate-secrets.sh, puis docker compose up -d}"
: "${RMM_DB_CONSOLE_DATA_PASSWORD:?RMM_DB_CONSOLE_DATA_PASSWORD manquant : lancer ./generate-secrets.sh, puis docker compose up -d}"
here=$(cd "$(dirname "$0")" && pwd)
# Au tout premier démarrage, l'image de PostgreSQL passe ses scripts d'initialisation sur un serveur
# provisoire joignable par la socket seulement (la sonde de santé peut déjà le dire prêt) : attendre
# le vrai serveur, en TCP.
tries=0
until pg_isready --quiet; do
  tries=$((tries + 1))
  [ "$tries" -le 60 ] || { echo "PostgreSQL ($PGHOST) injoignable en TCP" >&2; exit 1; }
  sleep 1
done
# Session superutilisateur : search_path figé dès la connexion (issue #149), en plus du `SET` en tête de
# roles.sql. Aucun nom ne se résout dans un schéma qu'un rôle applicatif peut écrire.
PGOPTIONS='-c search_path=pg_catalog,pg_temp'
export PGOPTIONS
exec psql --no-psqlrc -v ON_ERROR_STOP=1 --quiet -f "$here/roles.sql"
