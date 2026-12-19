#!/bin/sh
# Vérifie que chaque paquet de hors-image.txt est ABSENT de l'image construite (issue #257) :
#   sh verifier-hors-image.sh <dossier .output> <hors-image.txt>
# Échoue si un node_modules/<nom> existe sous .output ou si le nom du paquet figure dans un fichier de .output.
set -eu
[ "$#" -eq 2 ] || { echo "usage : verifier-hors-image.sh <.output> <hors-image.txt>" >&2; exit 2; }
output=$1
list=$2
status=0
while IFS='|' read -r name reason; do
  case "$name" in ''|'#'*) continue ;; esac
  if find "$output" -type d -path "*/node_modules/$name" | grep -q .; then
    echo "$name : présent dans $output (node_modules) alors qu'il est déclaré hors image" >&2; status=1
  elif grep -rqF -- "$name" "$output"; then
    echo "$name : référencé dans $output alors qu'il est déclaré hors image" >&2; status=1
  else
    echo "$name : absent de l'image (vérifié)"
  fi
done < "$list"
exit $status
