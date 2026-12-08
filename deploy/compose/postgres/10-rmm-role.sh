#!/bin/sh
# Premier démarrage de PostgreSQL seulement (docker-entrypoint-initdb.d) : rôle `rmm` de la console, NON
# superutilisateur, propriétaire de la base `rmm` ; la console y crée ses tables Better Auth dans le
# schéma `auth` (db:migrate, ADR 0013). Les autres rôles (`rmm_server` de rmm-server,
# `rmm_console_data` de la console pour les tables du parc, groupe `rmm_data` propriétaire du schéma
# `rmm`) sont posés à chaque `up` par le service db-roles (roles.sql, ADR 0031).
#
# Le mot de passe est lu dans l'environnement par psql (\getenv), jamais passé en argument (S11).
set -eu
: "${RMM_DB_PASSWORD:?RMM_DB_PASSWORD manquant}"
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<'SQL'
\getenv rmm_password RMM_DB_PASSWORD
CREATE ROLE rmm LOGIN PASSWORD :'rmm_password';
ALTER DATABASE rmm OWNER TO rmm;
SQL
