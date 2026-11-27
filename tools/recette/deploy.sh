#!/usr/bin/env bash
# Crée un déploiement d'une version de paquet vers une machine, attend la fin, affiche la cible.
#
#   deploy.sh <package_version_id> <machine> <nom du déploiement>
#
# Mêmes variables que api.sh ; ouvrir la session avant (« api.sh login »).
set -euo pipefail

[ $# -eq 3 ] || { sed -n '2,6p' "$0" >&2; exit 2; }
SP=$(cd "$(dirname "$0")" && pwd)

body=$(python3 -c 'import json,sys;print(json.dumps({"name":sys.argv[3],"package_version_id":sys.argv[1],"machine_ids":[sys.argv[2]]}))' "$1" "$2" "$3")
D=$("$SP/api.sh" POST /api/v1/deployments "$body" |
  python3 -c 'import json,sys;d=json.load(sys.stdin);print(d.get("id") or d)')
echo "déploiement $D"
t0=$(date +%s)

r=
for _ in $(seq 1 120); do
  r=$("$SP/api.sh" GET "/api/v1/deployments/$D/targets")
  st=$(echo "$r" | python3 -c 'import json,sys;print(json.load(sys.stdin)["items"][0]["status"])')
  case "$st" in succeeded* | failed | offline | cancelled) break ;; esac
  sleep 5
done
echo "$(($(date +%s) - t0)) s"
echo "$r" | python3 -c 'import json,sys;t=json.load(sys.stdin)["items"][0];print(t["status"],t["exit_code"],t["failure_reason"]);print((t["log_tail"] or "")[-600:])'
