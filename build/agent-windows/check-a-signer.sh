#!/bin/sh
# Ce que l'étape de signature reçoit de la compilation (Dockerfile, issue #291) : exactement un fichier
# ordinaire <cible>/rmm-agent.exe par cible demandée. Tout autre fichier, dossier ou lien est refusé AVANT
# le montage des secrets : la compilation exécute du code tiers, et finalize.sh signe chaque .exe trouvé.
#
# Usage : check-a-signer.sh <dossier> "<cibles séparées par des espaces>"
set -eu

[ $# -eq 2 ] || { echo 'usage : check-a-signer.sh <dossier> "<cibles>"' >&2; exit 2; }
[ -n "$2" ] || { echo "aucune cible demandée" >&2; exit 1; }
expected=$(for target in $2; do printf 'd %s\nf %s/rmm-agent.exe\n' "$target" "$target"; done | LC_ALL=C sort)
actual=$(cd "$1" && find . -mindepth 1 -printf '%y %P\n' | LC_ALL=C sort)
[ "$actual" = "$expected" ] || {
  printf 'contenu inattendu à signer dans %s\nattendu :\n%s\nreçu :\n%s\n' "$1" "$expected" "$actual" >&2
  exit 1
}
echo "à signer : $2"
