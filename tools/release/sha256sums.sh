#!/bin/sh
# Fichier SHA256SUMS d'un canal de release Sève des agents (issue #203), au format de `sha256sum` :
# « <empreinte>  <nom> » par ligne, le nom étant le NOM DE BASE du fichier, celui sous lequel
# `seve/release` le publie. Qui télécharge les fichiers d'une release dans un même dossier vérifie avec
# `sha256sum -c SHA256SUMS`.
#
#   sh tools/release/sha256sums.sh <SHA256SUMS à écrire> <fichier>...
#
# Lancé par les étapes « Empreintes » des workflows .seve/workflows/agent-*.yml, au tag `v*` seulement,
# avec les fichiers exacts de la release du canal. Refuse une liste vide, un chemin qui n'est pas un
# fichier (un motif sans correspondance reste tel quel en sh), un nom inattendu et deux fichiers de même
# nom (`seve/release` ne publie qu'un fichier par nom). Écrit le résultat d'un coup : rien en cas d'échec.
# Test : tools/releases-publiques.test.mjs.
set -eu

[ "$#" -ge 2 ] || { echo "usage : sha256sums.sh <SHA256SUMS> <fichier>..." >&2; exit 2; }
out=$1
shift

dir=$(dirname "$out")
mkdir -p "$dir"
tmp=$(mktemp "$dir/.SHA256SUMS.XXXXXX")
trap 'rm -f "$tmp"' EXIT

for f in "$@"; do
  [ -f "$f" ] || { echo "sha256sums.sh : « $f » n'est pas un fichier" >&2; exit 1; }
  name=$(basename "$f")
  # Noms publiables tels quels par seve/release (aucun renommage silencieux qui fausserait la liste).
  case "$name" in
    *[!A-Za-z0-9._+-]* | [!A-Za-z0-9]*) echo "sha256sums.sh : nom de fichier non publiable tel quel : $name" >&2; exit 1 ;;
  esac
  if cut -d' ' -f3- "$tmp" | grep -Fxq -- "$name"; then
    echo "sha256sums.sh : deux fichiers nommés « $name » : un nom par fichier dans une release" >&2
    exit 1
  fi
  sum=$(sha256sum < "$f" | cut -d' ' -f1)
  printf '%s  %s\n' "$sum" "$name" >> "$tmp"
done

mv "$tmp" "$out"
trap - EXIT
cat "$out"
