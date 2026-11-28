#!/bin/sh
# Version d'un binaire Windows de RECETTE (workflow agent-windows-recette.yml, à la demande) :
# version livrée avec le correctif + 1 et un suffixe de pré-version horodaté, par exemple
# 0.1.0 -> 0.1.1-recette.20261128104500. Strictement supérieure à la version livrée (ordre semver),
# différente à chaque construction (le serveur refuse de republier une version).
#
# Réécrit la version de [workspace.package] dans <racine>/Cargo.toml et celle des paquets du workspace
# (rmm-*, sans « source ») dans <racine>/Cargo.lock : à n'appeler que dans la COPIE DE TRAVAIL d'un job,
# jamais sur le dépôt. Affiche la nouvelle version sur la sortie standard.
#
# Usage : recette-version.sh [racine]     (RECETTE_STAMP : horodatage imposé, pour les tests)
set -eu

root=${1:-.}
manifest="$root/Cargo.toml"
lock="$root/Cargo.lock"
fail() { echo "recette-version : $*" >&2; exit 1; }

current=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$manifest" | head -n 1)
[ -n "$current" ] || fail "version introuvable dans $manifest"
major=${current%%.*}
rest=${current#*.}
minor=${rest%%.*}
patch=${rest#*.}
case "$major.$minor.$patch" in
  *[!0-9.]* | .* | *..* | *.) fail "version livrée inattendue (X.Y.Z attendu) : $current" ;;
esac
[ "$major.$minor.$patch" = "$current" ] || fail "version livrée inattendue : $current"

stamp=${RECETTE_STAMP:-$(date -u +%Y%m%d%H%M%S)}
case "$stamp" in
  '' | *[!0-9]*) fail "horodatage invalide : $stamp" ;;
esac
version="$major.$minor.$((patch + 1))-recette.$stamp"

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT

awk -v v="$version" '
  /^\[workspace\.package\]$/ { section = 1; print; next }
  /^\[/ { section = 0 }
  section && !done && /^version = "/ { print "version = \"" v "\""; done = 1; next }
  { print }
  END { if (!done) exit 3 }
' "$manifest" > "$tmp" || fail "version non réécrite dans $manifest"
cat "$tmp" > "$manifest"

awk -v v="$version" -v old="$current" '
  function flush(   i, line) {
    for (i = 1; i <= n; i++) {
      line = buf[i]
      if (workspace && !registry && line == "version = \"" old "\"") {
        line = "version = \"" v "\""
        count++
      }
      print line
    }
    n = 0; workspace = 0; registry = 0
  }
  /^\[\[package\]\]$/ { flush() }
  /^name = "rmm-/ { workspace = 1 }
  /^source = / { registry = 1 }
  { buf[++n] = $0 }
  END { flush(); if (count == 0) exit 3 }
' "$lock" > "$tmp" || fail "aucun paquet du workspace dans $lock"
cat "$tmp" > "$lock"

echo "$version"
