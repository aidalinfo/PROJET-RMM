#!/bin/sh
# Tests des scripts de construction de l'agent Windows (job agent-build-scripts de checks.yml) :
# version de recette (recette-version.sh) et contrôle des binaires extraits (check-dist.sh), sur des
# copies temporaires du Cargo.toml et du Cargo.lock du dépôt et de faux binaires.
#
#   sh build/agent-windows/tests/ci.sh
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
scripts="$root/build/agent-windows"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
ok() { echo "ok - $1"; }
ko() { echo "ÉCHEC - $1" >&2; failures=$((failures + 1)); }
check() { if eval "$2"; then ok "$1"; else ko "$1"; fi; }

ws_version() { sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$1" | head -n 1; }
current=$(ws_version "$root/Cargo.toml")
major=${current%%.*}; rest=${current#*.}; minor=${rest%%.*}; patch=${rest#*.}
expected="$major.$minor.$((patch + 1))-recette.20261128104500"

# --- recette-version.sh -------------------------------------------------------------------------
mkdir "$work/ws"
cp "$root/Cargo.toml" "$root/Cargo.lock" "$work/ws/"
version=$(RECETTE_STAMP=20261128104500 sh "$scripts/recette-version.sh" "$work/ws")
check "version de recette = patch + 1 et suffixe horodaté" '[ "$version" = "$expected" ]'
check "Cargo.toml réécrit" '[ "$(ws_version "$work/ws/Cargo.toml")" = "$expected" ]'
members=$(grep -c '^name = "rmm-' "$root/Cargo.lock")
rewritten=$(grep -c "^version = \"$expected\"" "$work/ws/Cargo.lock")
check "chaque paquet du workspace réécrit dans Cargo.lock ($members)" '[ "$rewritten" = "$members" ] && [ "$members" -gt 0 ]'
changed=$(diff "$root/Cargo.lock" "$work/ws/Cargo.lock" | grep -c '^>' || true)
check "aucun paquet du registre touché" '[ "$changed" = "$members" ]'
changed=$(diff "$root/Cargo.toml" "$work/ws/Cargo.toml" | grep -c '^>' || true)
check "une seule ligne changée dans Cargo.toml" '[ "$changed" = 1 ]'
check "le dépôt n'est pas touché" '[ "$(ws_version "$root/Cargo.toml")" = "$current" ]'
check "une version de recette ne se réécrit pas une seconde fois" \
  '! RECETTE_STAMP=1 sh "$scripts/recette-version.sh" "$work/ws" 2> /dev/null'
check "horodatage invalide refusé" \
  '! RECETTE_STAMP=abc sh "$scripts/recette-version.sh" "$work/ws" 2> /dev/null'
mkdir "$work/vide"
printf '[workspace.package]\nversion = "1.2.3"\n' > "$work/vide/Cargo.toml"
printf '[[package]]\nname = "serde"\nversion = "1.2.3"\nsource = "registry+x"\n' > "$work/vide/Cargo.lock"
check "Cargo.lock sans paquet du workspace refusé" \
  '! sh "$scripts/recette-version.sh" "$work/vide" 2> /dev/null'
check "la version de recette passe le contrôle de l agent (caractères, 64 au plus)" \
  'printf "%s" "$version" | grep -Eq "^[0-9A-Za-z][0-9A-Za-z.+_-]{0,63}$"'

# --- check-dist.sh ------------------------------------------------------------------------------
fake_dist() { # <dossier> <version> <marqueur : 0|1>
  for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
    mkdir -p "$1/$target"
    if [ "$3" = 1 ]; then printf 'MZ...RMM_RECETTE_SCM...' > "$1/$target/rmm-agent.exe"
    else printf 'MZ...agent livré...' > "$1/$target/rmm-agent.exe"; fi
  done
  cat > "$1/manifest.json" <<JSON
{
  "product": "rmm-agent",
  "version": "$2",
  "files": [
    {"name": "rmm-agent.exe", "path": "x86_64-pc-windows-msvc/rmm-agent.exe"},
    {"name": "rmm-agent.exe", "path": "aarch64-pc-windows-msvc/rmm-agent.exe"}
  ]
}
JSON
}
fake_dist "$work/livre" "$current" 0
fake_dist "$work/recette" "$expected" 1
fake_dist "$work/livre-pollue" "$current" 1
fake_dist "$work/recette-vide" "$expected" 0
check "construction livrée acceptée" 'sh "$scripts/check-dist.sh" livre "$work/livre" "$root/Cargo.toml" > /dev/null'
check "construction livrée contenant le code de recette refusée" \
  '! sh "$scripts/check-dist.sh" livre "$work/livre-pollue" "$root/Cargo.toml" 2> /dev/null'
check "construction livrée d une autre version refusée" \
  '! sh "$scripts/check-dist.sh" livre "$work/recette" "$root/Cargo.toml" 2> /dev/null'
check "binaire de recette accepté" 'sh "$scripts/check-dist.sh" recette "$work/recette" "$expected" > /dev/null'
check "binaire de recette sans le code de recette refusé" \
  '! sh "$scripts/check-dist.sh" recette "$work/recette-vide" "$expected" 2> /dev/null'
check "binaire de recette à la version livrée refusé" \
  '! sh "$scripts/check-dist.sh" recette "$work/livre-pollue" "$current" 2> /dev/null'
rm "$work/recette/aarch64-pc-windows-msvc/rmm-agent.exe"
check "cible manquante refusée" '! sh "$scripts/check-dist.sh" recette "$work/recette" "$expected" > /dev/null 2>&1'

[ "$failures" = 0 ] || { echo "$failures échec(s)" >&2; exit 1; }
echo "scripts de construction de l'agent Windows : tout est vert"
