#!/bin/sh
# Release (issue #257, avis de relecture) : le tag annoncé comme source de l'artefact doit pointer sur le
# commit réellement construit. Lancé par les workflows de release (tag `v*`), avec git, avant la construction.
#
#   sh build/licences/verifier-tag.sh <tag> <sha construit>
#
# Échoue si le tag est introuvable ou pointe ailleurs, ou si le répertoire de travail n'est pas au commit
# construit : la vérification ne peut pas conclure, donc elle refuse (jamais de succès par défaut).
set -eu

[ "$#" -eq 2 ] || { echo "usage : verifier-tag.sh <tag> <sha>" >&2; exit 2; }
tag=$1
sha=$2
printf '%s' "$sha" | grep -Eq '^[0-9a-f]{40}$' || { echo "SHA invalide : $sha" >&2; exit 1; }
case "$tag" in v[0-9]*) ;; *) echo "tag de release attendu (vX.Y.Z) : $tag" >&2; exit 1 ;; esac

tagged=$(git rev-parse -q --verify "refs/tags/$tag^{commit}") \
  || { echo "tag $tag introuvable dans ce dépôt : impossible de prouver qu'il pointe sur $sha" >&2; exit 1; }
[ "$tagged" = "$sha" ] \
  || { echo "le tag $tag pointe sur $tagged, pas sur le commit construit $sha" >&2; exit 1; }
head=$(git rev-parse HEAD)
[ "$head" = "$sha" ] \
  || { echo "le répertoire de travail est à $head, pas au commit construit $sha" >&2; exit 1; }
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
[ "$tag" = "v$version" ] \
  || { echo "le tag $tag ne correspond pas à la version v$version de Cargo.toml" >&2; exit 1; }
echo "tag $tag -> $sha : cohérent (version $version)"
