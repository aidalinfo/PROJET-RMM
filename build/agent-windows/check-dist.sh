#!/bin/sh
# Contrôle des binaires Windows extraits de l'image (dist/), après la construction :
#   livre    : construction livrée (agent-windows.yml : tag, demande, nuit, push sur main) : version = celle de Cargo.toml,
#              AUCUN binaire ne contient le code de recette ;
#   recette  : binaire de recette (agent-windows-recette.yml) : version = celle attendue
#              (suffixe -recette.), TOUS les binaires contiennent le code de recette.
# Le code de recette se reconnaît au nom de sa variable, RMM_RECETTE_SCM, qui n'existe que dans
# crates/agent-windows-host/src/recette.rs (feature « recette »).
#
# Usage : check-dist.sh livre <dist> [Cargo.toml]
#         check-dist.sh recette <dist> <version attendue>
set -eu

mode=${1:-}
dist=${2:-}
fail() { echo "check-dist ($mode) : $*" >&2; exit 1; }
[ -n "$dist" ] || fail "usage : check-dist.sh livre|recette <dist> [Cargo.toml | version]"

case "$mode" in
  livre)
    workspace_manifest=${3:-Cargo.toml}
    expected=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$workspace_manifest" | head -n 1)
    [ -n "$expected" ] || fail "version introuvable dans $workspace_manifest"
    case "$expected" in *-recette*) fail "version livrée de recette : $expected" ;; esac
    ;;
  recette)
    expected=${3:-}
    case "$expected" in *-recette.*) ;; *) fail "version de recette attendue, reçu « $expected »" ;; esac
    ;;
  *) fail "mode inconnu (livre ou recette)" ;;
esac

manifest="$dist/manifest.json"
[ -f "$manifest" ] || fail "$manifest absent"
version=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' "$manifest")
[ "$version" = "$expected" ] || fail "version du manifeste « $version », attendue « $expected »"

for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
  exe="$dist/$target/rmm-agent.exe"
  [ -f "$exe" ] || fail "$exe absent"
  grep -q "\"path\": \"$target/rmm-agent.exe\"" "$manifest" || fail "$target absent du manifeste"
  if grep -aq RMM_RECETTE_SCM "$exe"; then recette=1; else recette=0; fi
  case "$mode" in
    livre) [ "$recette" = 0 ] || fail "$exe contient le code de recette" ;;
    recette) [ "$recette" = 1 ] || fail "$exe ne contient pas le code de recette" ;;
  esac
  echo "$target : version $version, code de recette : $recette"
done
