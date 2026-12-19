#!/bin/sh
# Assemble le DOSSIER DE LICENCES d'un artefact (issue #257, AGPL-3.0) : cinq fichiers, à poser à l'endroit
# documenté de l'artefact (docs/exploitation/licences.md).
#
#   sh build/licences/assembler.sh <dossier> <artefact> <dockerfile ou doc de construction> [fragment]...
#
#   LICENSE                  texte complet de la licence (copie octet pour octet de /LICENSE, jamais modifié)
#   NOTICE                   NOTICE du dépôt (copie octet pour octet)
#   COPYRIGHT.txt            mention de copyright et d'absence de garantie
#   SOURCE.txt               code source correspondant (AGPL §6) : liens dérivés du dépôt et du tag, construction
#   THIRD-PARTY-NOTICES.txt  composants tiers de CET artefact : les fragments donnés (inventaire généré, textes)
#
# Le dépôt et la version viennent de /Cargo.toml (`repository`, `version` de [workspace.package]) : aucune
# adresse n'est écrite ici. Jamais lancé en local : lancé dans l'image de construction.
#
# QUEL SOURCE ANNONCER (avis de relecture juridique sur 1cebce8) : le source doit être celui de l'artefact
# construit, pas une déduction de Cargo.toml.
#   GIT_COMMIT         commit construit (SHA hexadécimal de 40 caractères)
#   SOURCE_REF         référence construite (`refs/tags/v0.17.8`, `refs/heads/…`), passée par le workflow
#   SOURCE_REPOSITORY  URL https effective du dépôt (fork), facultative
# - Construction de RELEASE (SOURCE_REF = refs/tags/v…) : le tag doit valoir v<version de Cargo.toml> et
#   GIT_COMMIT doit être un SHA complet, sinon la construction ÉCHOUE. Le dépôt est celui de Cargo.toml
#   (celui qui porte ce tag). Que le tag pointe bien sur GIT_COMMIT se vérifie dans le workflow, avec git :
#   build/licences/verifier-tag.sh.
# - Hors release (fork, version modifiée, branche) : source = SOURCE_REPOSITORY au commit exact. Sans
#   SOURCE_REPOSITORY, AUCUN repli vers le dépôt amont : SOURCE.txt dit que le dépôt n'est pas configuré et
#   donne le commit.
set -eu

[ "$#" -ge 3 ] || { echo "usage : assembler.sh <dossier> <artefact> <construction> [fragment]..." >&2; exit 2; }
dir=$1
artefact=$2
build_doc=$3
shift 3

root=$(cd "$(dirname "$0")/../.." && pwd)
manifest=$root/Cargo.toml
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$manifest" | head -n 1)
cargo_repository=$(sed -n '/^\[workspace.package\]/,/^\[/s/^repository = "\(.*\)"/\1/p' "$manifest" | head -n 1)
[ -n "$version" ] || { echo "version introuvable dans $manifest" >&2; exit 1; }
[ -n "$cargo_repository" ] || { echo "repository introuvable dans $manifest" >&2; exit 1; }
cargo_repository=${cargo_repository%/}
. "$root/build/licences/source-lib.sh"
compute_source "$version" "$cargo_repository"

mkdir -p "$dir"
cp "$root/LICENSE" "$dir/LICENSE"
cp "$root/NOTICE" "$dir/NOTICE"

cat > "$dir/COPYRIGHT.txt" <<TEXT
PALMI — $artefact $version
Copyright (C) 2026 Aidalinfo / Pulse myIT

Ce programme est un logiciel libre : vous pouvez le redistribuer et le modifier selon les termes de la
licence publique générale GNU Affero (GNU AGPL), version 3 uniquement, telle que publiée par la Free
Software Foundation. Le texte complet est dans le fichier LICENSE.

Ce programme est distribué dans l'espoir qu'il sera utile, mais SANS AUCUNE GARANTIE ; sans même la
garantie implicite de COMMERCIALISATION ou d'ADÉQUATION À UN USAGE PARTICULIER. Voir la licence AGPL
pour plus de détails.

This program is free software: you can redistribute it and/or modify it under the terms of the GNU
Affero General Public License, version 3 only, as published by the Free Software Foundation. The full
text is in the LICENSE file.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even
the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero General
Public License for more details.

Composants tiers : THIRD-PARTY-NOTICES.txt et NOTICE. / Third-party components: THIRD-PARTY-NOTICES.txt and NOTICE.
TEXT

write_source_txt "$dir/SOURCE.txt" "$artefact" "$version" "$build_doc"

{
  echo "NOTICES DES COMPOSANTS TIERS / THIRD-PARTY NOTICES — $artefact $version"
  echo
  echo "Composants tiers embarqués dans cet artefact. Le code du produit est sous AGPL-3.0-only (LICENSE) ;"
  echo "les mentions propres au dépôt (ressources distribuées, implémentations de référence) sont dans NOTICE."
  echo
  for fragment in "$@"; do
    [ -s "$fragment" ] || { echo "fragment de notices vide ou absent : $fragment" >&2; exit 1; }
    echo "=============================================================================="
    echo "Source : $(basename "$fragment")"
    echo "=============================================================================="
    cat "$fragment"
    echo
  done
} > "$dir/THIRD-PARTY-NOTICES.txt"

# Un champ modèle de licence (« <year> », « <owner> ») dans les notices tierces serait un avis de copyright inventé
# ou incomplet : refus (avis de relecture du 2026-12-19). LICENSE (texte AGPL intact) n'est pas concerné.
if grep -nE '<year>|<owner>' "$dir/THIRD-PARTY-NOTICES.txt" "$dir/NOTICE" "$dir/COPYRIGHT.txt" >&2; then
  echo "notices livrées : champ modèle <year> ou <owner> interdit (copyright non renseigné)" >&2
  exit 1
fi

# Source annoncé, lisible par la console au démarrage (SOURCE_JSON=<fichier>, facultatif) : même calcul que SOURCE.txt,
# jamais de valeur inventée (champ vide quand l'information manque).
if [ -n "${SOURCE_JSON:-}" ]; then
  json_commit=$commit; [ "$json_commit" = unknown ] && json_commit=
  if [ "$release" = 1 ]; then json_ref="refs/tags/$tag"; else json_ref=${SOURCE_REF:-}; fi
  printf '%s' "$json_ref" | grep -Eq '^refs/[A-Za-z0-9._/-]*$' || json_ref=
  printf '{"repository":"%s","commit":"%s","ref":"%s"}\n' "$repository" "$json_commit" "$json_ref" > "$SOURCE_JSON"
fi

for file in LICENSE NOTICE COPYRIGHT.txt SOURCE.txt THIRD-PARTY-NOTICES.txt; do
  [ -s "$dir/$file" ] || { echo "$dir/$file vide" >&2; exit 1; }
done
cmp -s "$root/LICENSE" "$dir/LICENSE" || { echo "LICENSE altérée" >&2; exit 1; }
echo "licences : $artefact $version -> $dir ($(ls "$dir" | tr '\n' ' '))" >&2
