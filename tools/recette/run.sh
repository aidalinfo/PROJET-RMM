#!/usr/bin/env bash
# Exécute un script sur une machine et affiche le résultat (statut, code, durée, sorties).
#
#   run.sh <machine> <contexte system|logged_on_user> <fichier>
#
# Mêmes variables que api.sh ; ouvrir la session avant (« api.sh login »). Interpréteur :
# RMM_RUN_SHELL (powershell par défaut ; cmd, sh ou bash).
set -euo pipefail

[ $# -eq 3 ] || { sed -n '2,6p' "$0" >&2; exit 2; }
SP=$(cd "$(dirname "$0")" && pwd)
STATE=${RMM_STATE_DIR:-${TMPDIR:-/tmp}/rmm-recette}
mkdir -p "$STATE"
BODY=$STATE/execution.json

python3 -c 'import json,sys;print(json.dumps({"machine_ids":[sys.argv[1]],"context":sys.argv[2],"shell":sys.argv[4],"script":open(sys.argv[3],encoding="utf-8").read(),"timeout_secs":900}))' \
  "$1" "$2" "$3" "${RMM_RUN_SHELL:-powershell}" >"$BODY"

E=$("$SP/api.sh" POST /api/v1/executions "@$BODY" |
  python3 -c 'import json,sys;print(json.load(sys.stdin)["execution"]["id"])')
echo "exécution $E"

r=
for _ in $(seq 1 300); do
  r=$("$SP/api.sh" GET "/api/v1/executions/$E/results")
  if echo "$r" | python3 -c 'import json,sys;s=json.load(sys.stdin)["items"][0]["status"];sys.exit(0 if s in ("completed","failed","timed_out","cancelled","offline") else 1)'; then
    break
  fi
  sleep 3
done
echo "$r" | python3 -c 'import json,sys;r=json.load(sys.stdin)["items"][0];print(r["status"],r["exit_code"],r["duration_ms"],"ms");print(r["stdout"][-2500:]);print(r["stderr"][-1200:])'
