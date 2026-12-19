#!/bin/sh
# Inventaire des modules Go embarqués dans le binaire Caddy de l'image rmm-caddy (issue #257) : pour chaque module
# du graphe compilé, sa version et le texte de ses fichiers LICENSE / COPYING / NOTICE (cache de modules de Go).
# À lancer dans l'étape `builder` du Dockerfile, APRÈS `go build` (le cache est rempli, rien n'est téléchargé).
#
#   sh inventaire-go.sh <dossier du module main> <sortie>     (GOOS, GOARCH, GOFLAGS comme pour la compilation)
set -eu
[ "$#" -eq 2 ] || { echo "usage : inventaire-go.sh <dossier> <sortie>" >&2; exit 2; }
cd "$1"
output=$2
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Modules de dépendance (version non vide : le module main n'en a pas), un par ligne : chemin version dossier.
go list -mod=readonly -deps -f '{{if .Module}}{{if .Module.Version}}{{.Module.Path}} {{.Module.Version}} {{.Module.Dir}}{{end}}{{end}}' . \
  | sort -u > "$work/modules"
[ -s "$work/modules" ] || { echo "aucun module Go : go list vide ?" >&2; exit 1; }
count=$(wc -l < "$work/modules" | tr -d ' ')

{
  echo "NOTICES-TIERCES (modules Go) : Caddy et ses modules (caddy-l4 compris)"
  echo "Modules tiers : $count"
  echo "Généré par deploy/compose/caddy/licences/inventaire-go.sh d'après go.mod/go.sum ; texte des licences tel"
  echo "que publié par chaque module. Caddy : Apache-2.0 (conserver les fichiers NOTICE reproduits ci-dessous)."
  echo
} > "$output"
: > "$work/seen"
while read -r path version dir; do
  files=$(find "$dir" -maxdepth 1 -type f \( -iname 'LICENSE*' -o -iname 'LICENCE*' -o -iname 'COPYING*' -o -iname 'NOTICE*' -o -iname 'UNLICENSE*' -o -iname 'PATENTS*' \) | sort)
  [ -n "$files" ] || { echo "$path $version : aucun fichier de licence : refusé (issue #257)" >&2; exit 1; }
  {
    echo "------------------------------------------------------------------------------"
    echo "$path $version"
  } >> "$output"
  printf '%s\n' "$files" | while IFS= read -r file; do
    hash=$(sha256sum "$file" | cut -d' ' -f1)
    id=$(grep "^$hash " "$work/seen" | cut -d' ' -f2 || true)
    if [ -n "$id" ]; then
      echo "Texte ($(basename "$file")) : identique à celui du module « $id »" >> "$output"
    else
      echo "$hash $path" >> "$work/seen"
      { echo "Texte ($(basename "$file")) :"; sed 's/^/    /' "$file"; } >> "$output"
    fi
  done
done < "$work/modules"
echo "inventaire Go : $count modules -> $output" >&2
