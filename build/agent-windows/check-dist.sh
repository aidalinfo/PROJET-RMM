#!/bin/sh
# Contrôle des binaires Windows extraits de l'image (dist/), après la construction :
#   livre    : construction livrée (agent-windows.yml : tag, demande, nuit, push sur main) : version = celle de Cargo.toml,
#              AUCUN binaire ne contient le code de recette ;
#   recette  : binaire de recette (agent-windows-recette.yml) : version = celle attendue
#              (suffixe -recette.), TOUS les binaires contiennent le code de recette.
#   signe    : construction livrée au tag `v*` quand la signature est active (signature-azure.conf,
#              ADR 0032) : manifeste `signing: "azure"`, `signed: true` pour lui et pour chaque binaire.
# Dans les deux modes, chaque binaire porte sa ressource VERSIONINFO à la version attendue
# (check-versioninfo.sh, issue #154).
# Le code de recette se reconnaît au nom de sa variable, RMM_RECETTE_SCM, qui n'existe que dans
# crates/agent-windows-host/src/recette.rs (feature « recette »).
#
# Usage : check-dist.sh livre <dist> [Cargo.toml]
#         check-dist.sh recette <dist> <version attendue>
#         check-dist.sh signe <dist>
set -eu

mode=${1:-}
dist=${2:-}
fail() { echo "check-dist ($mode) : $*" >&2; exit 1; }
[ -n "$dist" ] || fail "usage : check-dist.sh livre|recette <dist> [Cargo.toml | version]"

if [ "$mode" = signe ]; then
  manifest="$dist/manifest.json"
  [ -f "$manifest" ] || fail "$manifest absent"
  grep -q '^  "signing": "azure",$' "$manifest" \
    || fail "binaires non signés par Azure Artifact Signing ($(grep '"signing"' "$manifest" | tr -d ' ,' || echo 'signing absent')) : secrets RMM_WINDOWS_SIGNING_* remis à ce run ?"
  grep -q '^  "signed": true,$' "$manifest" || fail "manifeste signed: false"
  if grep -q '"signed": false' "$manifest"; then fail "un binaire au moins n'est pas signé"; fi
  for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
    grep "\"path\": \"$target/rmm-agent.exe\"" "$manifest" | grep -q '"signed": true' \
      || fail "$target/rmm-agent.exe non signé ou absent du manifeste"
  done
  echo "binaires signés par Azure Artifact Signing (manifeste vérifié)"
  exit 0
fi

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
  *) fail "mode inconnu (livre, recette ou signe)" ;;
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
  sh "$(dirname "$0")/check-versioninfo.sh" "$exe" "$version" || fail "$exe sans VERSIONINFO conforme"
  # Licence AGPL et notices tierces embarquées (issue #257) : l'exe se distribue seul, `install` les écrit.
  grep -aq 'GNU AFFERO GENERAL PUBLIC LICENSE' "$exe" || fail "$exe : texte de l'AGPL non embarqué (issue #257)"
  grep -aq 'NOTICES-TIERCES (composants Rust)' "$exe" || fail "$exe : notices tierces non embarquées (issue #257)"
  echo "$target : version $version, code de recette : $recette"
done
