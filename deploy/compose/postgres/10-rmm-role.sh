#!/bin/sh
# Premier démarrage de PostgreSQL seulement (docker-entrypoint-initdb.d) : rôle applicatif `rmm`, NON
# superutilisateur, propriétaire de la base `rmm`. rmm-server y crée son schéma `rmm` (migrations au
# démarrage, E2) et la console ses tables Better Auth dans le schéma `auth` (db:migrate, ADR 0013).
#
# Le mot de passe est lu dans l'environnement par psql (\getenv), jamais passé en argument (S11).
set -eu
: "${RMM_DB_PASSWORD:?RMM_DB_PASSWORD manquant}"
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<'SQL'
\getenv rmm_password RMM_DB_PASSWORD
CREATE ROLE rmm LOGIN PASSWORD :'rmm_password';
ALTER DATABASE rmm OWNER TO rmm;
SQL
