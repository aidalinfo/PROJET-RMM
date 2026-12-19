#!/bin/sh
# Inventaire des composants tiers RUST embarqués dans un artefact (issue #257) : écrit un fichier de notices
# avec, pour chaque crate du graphe compilé (dépendances normales, pour chaque cible demandée), sa version,
# son expression de licence, son dépôt et le texte de ses fichiers LICENSE / COPYING / NOTICE, tels que
# publiés dans le paquet du registre. Les crates du workspace (code du produit, AGPL-3.0-only) sont exclus.
#
#   sh build/licences/inventaire-rust.sh <paquet> <sortie> <cible>...
#   ex. sh build/licences/inventaire-rust.sh rmm-agent /tmp/notices.txt x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
#
# À lancer dans l'image de construction, APRÈS `cargo fetch --locked` (les sources des crates sont lues dans
# $CARGO_HOME/registry/src ; rien n'est téléchargé ici : `cargo tree --offline --locked`). Jamais en local
# (CLAUDE.md). Un texte de licence identique n'est écrit qu'une fois ; les crates suivants y renvoient.
#
# STRICT (avis de relecture juridique) : échoue, avec la LISTE de tous les crates en cause, si un composant n'a pas
# son fichier de licence dans le paquet publié, ou si une licence à avis (MIT, BSD, ISC, Zlib…) est publiée sans
# aucune mention de copyright. Aucune exception silencieuse, aucun texte de remplacement : un composant sans
# texte propre se règle à la main (le retirer, obtenir son texte), pas en le déclarant complet. L'inventaire
# produit n'est jamais déclaré exhaustif.
# Les licences à obligations particulières (Apache-2.0 avec NOTICE, BSD, MPL, OFL, Unicode…) sont listées
# en tête (« Attributions particulières ») pour que la relecture juridique les voie.
set -eu

[ "$#" -ge 3 ] || { echo "usage : inventaire-rust.sh <paquet> <sortie> <cible>..." >&2; exit 2; }
package=$1
output=$2
shift 2

root=$(cd "$(dirname "$0")/../.." && pwd)
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
[ -n "$version" ] || { echo "version introuvable dans $root/Cargo.toml" >&2; exit 1; }
registry=${CARGO_HOME:-$HOME/.cargo}/registry/src

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tab=$(printf '\t')

: > "$work/raw"
for target in "$@"; do
  cargo tree --manifest-path "$root/Cargo.toml" --locked --offline -p "$package" --target "$target" \
    -e normal --prefix none --format '{p}|{l}|{r}' >> "$work/raw"
done

# « nom vX.Y.Z[ (proc-macro)][ (*)]|licence|dépôt » -> « nom<TAB>version<TAB>licence<TAB>dépôt », sans les
# crates du workspace (chemin entre parenthèses) ni les doublons.
awk -F'|' '
  $1 ~ / \(\// { next }
  { split($1, p, " "); version = p[2]; sub(/^v/, "", version)
    printf "%s\t%s\t%s\t%s\n", p[1], version, $2, $3 }
' "$work/raw" | sort -u > "$work/crates"
[ -s "$work/crates" ] || { echo "aucun composant tiers pour $package : cargo tree vide ?" >&2; exit 1; }
count=$(wc -l < "$work/crates" | tr -d ' ')

# Fichiers de licence d'un crate : LICENSE*, LICENCE*, COPYING*, UNLICENSE*, NOTICE*, COPYRIGHT* à la racine.
# Texte fourni À LA MAIN pour un crate qui n'en publie pas : build/licences/composants/rust/<nom>-<version>/ (LICENSE*
# et ORIGINE.txt : où et quand le texte a été relevé). Lié à la version : une montée de version oblige à revérifier.
manual_dir() {
  dir=$root/build/licences/composants/rust/$1-$2
  if [ -d "$dir" ] && [ -s "$dir/ORIGINE.txt" ]; then echo "$dir"; fi
}

license_files() {
  for dir in "$registry"/*/"$1-$2"; do
    [ -d "$dir" ] || continue
    find "$dir" -maxdepth 1 -type f \( -iname 'LICENSE*' -o -iname 'LICENCE*' -o -iname 'COPYING*' \
      -o -iname 'UNLICENSE*' -o -iname 'NOTICE*' -o -iname 'COPYRIGHT*' \) | sort
    return 0
  done
}

{
  echo "NOTICES-TIERCES (composants Rust) : $package $version"
  echo "Cibles : $*"
  echo "Composants tiers recensés : $count"
  echo "Liste produite automatiquement par build/licences/inventaire-rust.sh à partir de Cargo.lock (cargo tree) ;"
  echo "texte des licences et avis de copyright tels que publiés par chaque crate. Elle n'est PAS déclarée exhaustive :"
  echo "les composants de la bibliothèque C ou du système hôte ne sont pas des crates et ne figurent pas ici."
  echo "Le code du produit lui-même est sous AGPL-3.0-only (fichier LICENSE)."
  echo
  echo "== Attributions particulières =="
  echo "Apache-2.0 : conserver les fichiers NOTICE (reproduits ci-dessous quand le crate en publie un) ;"
  echo "BSD, MIT, ISC, Zlib, Unicode : conserver l'avis de copyright et les conditions (reproduits) ;"
  echo "MPL-2.0 : le code source des fichiers MPL est celui du crate publié, disponible auprès de son dépôt ;"
  echo "OFL, CC0, Unlicense : voir le texte reproduit."
  particular=$(awk -F'\t' '$3 ~ /BSD|MPL|OFL|Unicode|OpenSSL|CC-BY|LGPL|GPL|Zlib|ISC|Apache/ { printf "  - %s %s : %s\n", $1, $2, $3 }' "$work/crates")
  if [ -n "$particular" ]; then printf '%s\n' "$particular"; fi
  echo
} > "$output"

# Dédoublonnage : seuls les textes LONGS et identiques (Apache-2.0, GPL…, qui ne portent aucun copyright propre) sont
# renvoyés vers le premier ; les textes courts (MIT, BSD, ISC…) sont toujours reproduits en entier avec leur copyright.
: > "$work/seen"
: > "$work/problems"
needs_copyright='MIT|BSD|ISC|Zlib|X11|Unicode|0BSD'
while IFS="$tab" read -r name ver lic repo; do
  files=$(license_files "$name" "$ver")
  origin=
  if [ -z "$files" ]; then
    manual=$(manual_dir "$name" "$ver")
    if [ -n "$manual" ]; then
      files=$(find "$manual" -maxdepth 1 -type f ! -name ORIGINE.txt | sort)
      origin=$manual/ORIGINE.txt
    fi
  fi
  if [ -z "$files" ]; then
    pending=$root/build/licences/composants/rust/$name-$ver/EN_ATTENTE.txt
    if [ -s "$pending" ]; then
      # Composant « en attente de décision » : consigné dans les notices avec la source de la question, MAIS le
      # contrôle ne passe pas (aucun texte de licence n'est fabriqué).
      {
        echo "------------------------------------------------------------------------------"
        echo "$name $ver"
        echo "Licence : ${lic:-non déclarée}"
        [ -z "$repo" ] || echo "Dépôt : $repo"
        sed 's/^/  /' "$pending"
      } >> "$output"
      echo "$name $ver : en attente de décision humaine (voir composants/rust/$name-$ver/EN_ATTENTE.txt) : aucun texte de licence publié" >> "$work/problems"
      continue
    fi
    echo "$name $ver : aucun fichier de licence dans le paquet publié (licence déclarée : ${lic:-aucune})" >> "$work/problems"
    continue
  fi
  if printf '%s' "$lic" | grep -Eq "$needs_copyright"; then
    if ! printf '%s\n' "$files" | while IFS= read -r file; do cat "$file"; done | grep -Eiq 'copyright|\(c\)|©'; then
      echo "$name $ver : licence $lic publiée sans aucune mention de copyright" >> "$work/problems"
      continue
    fi
  fi
  {
    echo "------------------------------------------------------------------------------"
    echo "$name $ver"
    echo "Licence : ${lic:-non déclarée (voir les fichiers ci-dessous)}"
    [ -z "$repo" ] || echo "Dépôt : $repo"
    if [ -n "$origin" ]; then
      echo "Le crate publié ne contient pas de fichier de licence : texte relevé à la main auprès du dépôt amont ;"
      sed 's/^/  /' "$origin"
    fi
  } >> "$output"
  printf '%s\n' "$files" | while IFS= read -r file; do
    hash=$(sha256sum "$file" | cut -d' ' -f1)
    size=$(wc -c < "$file" | tr -d ' ')
    id=$(grep "^$hash " "$work/seen" | cut -d' ' -f2- || true)
    if [ -n "$id" ] && [ "$size" -gt 4000 ]; then
      echo "Texte ($(basename "$file")) : identique à celui du composant « $id »" >> "$output"
    else
      [ -n "$id" ] || echo "$hash $name-$ver" >> "$work/seen"
      {
        echo "Texte ($(basename "$file")) :"
        sed 's/^/    /' "$file"
      } >> "$output"
    fi
  done
done < "$work/crates"

if [ -s "$work/problems" ]; then
  echo "inventaire Rust REFUSÉ pour $package : $(wc -l < "$work/problems" | tr -d ' ') composant(s) sans texte de licence exploitable (issue #257) :" >&2
  sed 's/^/  - /' "$work/problems" >&2
  exit 1
fi

echo "inventaire Rust : $count composants tiers pour $package ($*) -> $output" >&2
