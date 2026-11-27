#!/usr/bin/env bash
# Client de recette de l'API de la console (pile locale deploy/compose). Voir README.md.
#
#   api.sh login [courriel]               ouvre une session Better Auth (mot de passe de seed lu dans RMM_ENV_FILE)
#   api.sh token                          affiche un JWT de l'API (à passer par RMM_JWT, jamais en argument)
#   api.sh <MÉTHODE> <chemin> [json|@fichier]   appelle l'API, ex. api.sh GET /api/v1/machines
#
# Variables : RMM_BASE_URL (défaut https://console.rmm.localhost), RMM_ENV_FILE (obligatoire pour login),
# RMM_STATE_DIR (cookies de session ; défaut $TMPDIR/rmm-recette), RMM_CA_FILE (autorité de Caddy) ou
# RMM_INSECURE=1 (pile locale seulement).
set -euo pipefail
umask 077

BASE=${RMM_BASE_URL:-https://console.rmm.localhost}
STATE=${RMM_STATE_DIR:-${TMPDIR:-/tmp}/rmm-recette}
JAR=$STATE/jar.txt
mkdir -p "$STATE"
chmod 700 "$STATE"

TLS=()
if [ -n "${RMM_CA_FILE:-}" ]; then
  TLS=(--cacert "$RMM_CA_FILE")
elif [ "${RMM_INSECURE:-0}" = 1 ]; then
  TLS=(-k)
fi

if [ $# -lt 1 ]; then
  sed -n '2,10p' "$0" >&2
  exit 2
fi

if [ "$1" = login ]; then
  : "${RMM_ENV_FILE:?RMM_ENV_FILE : chemin du .env de la pile locale (RMM_SEED_PASSWORD)}"
  pw=$(sed -n 's/^RMM_SEED_PASSWORD=//p' "$RMM_ENV_FILE")
  [ -n "$pw" ] || { echo "RMM_SEED_PASSWORD absent de $RMM_ENV_FILE" >&2; exit 1; }
  # Le corps (qui contient le mot de passe) passe par l'entrée standard, jamais en argument (S11).
  RMM_EMAIL=${2:-admin@rmm.test} RMM_PW=$pw python3 -c \
    'import json,os;print(json.dumps({"email":os.environ["RMM_EMAIL"],"password":os.environ["RMM_PW"]}))' |
    curl -s ${TLS[@]+"${TLS[@]}"} -c "$JAR" -b "$JAR" -H 'content-type: application/json' -H "origin: $BASE" \
      --data-binary @- "$BASE/api/auth/sign-in/email" -o /dev/null -w 'login %{http_code}\n'
  exit 0
fi

tok=$(curl -s ${TLS[@]+"${TLS[@]}"} -b "$JAR" -c "$JAR" "$BASE/api/auth/token" |
  sed -n 's/.*"token":"\([^"]*\)".*/\1/p') || tok=
[ -n "$tok" ] || { echo "pas de jeton : lancer d'abord « api.sh login »" >&2; exit 1; }

if [ "$1" = token ]; then
  printf '%s\n' "$tok"
  exit 0
fi

# L'en-tête d'autorisation est lu depuis un descripteur, pas depuis la ligne de commande (S11).
DATA=()
if [ $# -ge 3 ]; then
  DATA=(--data-binary "$3")
fi
curl -s ${TLS[@]+"${TLS[@]}"} -X "$1" -H @<(printf 'authorization: Bearer %s\n' "$tok") \
  -H 'content-type: application/json' ${DATA[@]+"${DATA[@]}"} "$BASE$2"
echo
