#!/bin/sh
# Tests des scripts de construction de l'agent Windows (job agent-build-scripts de checks.yml) :
# version de recette (recette-version.sh), contrôle des binaires extraits (check-dist.sh), liste blanche
# des DLL importées (check-imports.sh, issue #44) et étape de
# signature des finalize.sh Windows, Linux et macOS (issue #39), sur des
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

# --- check-imports.sh (issue #44) -------------------------------------------------------------
# Imports réels de rmm-agent.exe v0.10.0 (x86_64, journal du run agent-windows du tag) : sas.dll et
# mfplat.dll, absentes de Windows Server Core, empêchaient l'agent de démarrer.
cat > "$work/imports-v0.10.0" <<'IMPORTS'
KERNEL32.dll
advapi32.dll
api-ms-win-core-synch-l1-2-0.dll
bcrypt.dll
bcryptprimitives.dll
combase.dll
crypt32.dll
d3d11.dll
dwmapi.dll
dxgi.dll
gdi32.dll
iphlpapi.dll
mfplat.dll
netapi32.dll
ntdll.dll
ole32.dll
oleaut32.dll
sas.dll
shell32.dll
user32.dll
userenv.dll
wevtapi.dll
ws2_32.dll
wtsapi32.dll
IMPORTS
check "imports de la v0.10.0 (sas.dll, mfplat.dll) refusés" \
  '! sh "$scripts/check-imports.sh" "$work/imports-v0.10.0" 2> "$work/imports.err" && grep -q "sas.dll" "$work/imports.err" && grep -q "mfplat.dll" "$work/imports.err"'
grep -vix -e sas.dll -e mfplat.dll "$work/imports-v0.10.0" > "$work/imports-corrige"
check "les mêmes imports sans sas.dll ni mfplat.dll acceptés" \
  'sh "$scripts/check-imports.sh" "$work/imports-corrige" > /dev/null'
printf 'kernel32.DLL\r\nUSER32.dll\n\n' > "$work/imports-casse"
check "casse et fins de ligne CRLF ignorées" 'sh "$scripts/check-imports.sh" "$work/imports-casse" > /dev/null'
for dll in mf.dll mfreadwrite.dll evr.dll dcomp.dll; do
  printf 'kernel32.dll\n%s\n' "$dll" > "$work/imports-$dll"
  check "$dll (hors de Server Core ou Windows N) refusée" \
    '! sh "$scripts/check-imports.sh" "$work/imports-$dll" 2> /dev/null'
done
printf 'kernel32.dll\nVCRUNTIME140.dll\n' > "$work/imports-crt"
check "CRT redistribuable refusée avec son message" \
  '! sh "$scripts/check-imports.sh" "$work/imports-crt" 2> "$work/crt.err" && grep -q "CRT redistribuable" "$work/crt.err"'
: > "$work/imports-vide"
check "liste d imports vide refusée (llvm-readobj muet)" \
  '! sh "$scripts/check-imports.sh" "$work/imports-vide" 2> /dev/null'
printf '# commentaire\n\n' > "$work/liste-vide"
check "liste blanche vide refusée" \
  '! sh "$scripts/check-imports.sh" "$work/imports-casse" "$work/liste-vide" 2> /dev/null'
check "la liste blanche ne contient aucune DLL facultative (sas.dll, mfplat.dll, mf*.dll)" \
  '! grep -iqE "^(sas|mf[a-z]*)\.dll" "$scripts/imports-autorisees.txt"'
check "le Dockerfile passe chaque binaire au contrôle des imports" \
  'grep -q "check-imports.sh \"/tmp/imports-\${target}\"" "$scripts/Dockerfile"'

# --- Signature (issue #39) : finalize.sh des trois systèmes -------------------------------------
# Faux binaire PE : en-tête MZ, e_lfanew = 64 (octet 0x3C), « PE\0\0 », Machine (u16 petit-boutiste).
fake_pe() { # <fichier> <machine : 8664|aa64>
  mkdir -p "$(dirname "$1")"
  { printf 'MZ'; head -c 58 /dev/zero; printf '\100\000\000\000'
    printf 'PE\000\000'
    case "$2" in 8664) printf '\144\206' ;; aa64) printf '\144\252' ;; esac
    head -c 64 /dev/zero; } > "$1"
}
win_dist() { # <dossier>
  rm -rf "$1"
  fake_pe "$1/x86_64-pc-windows-msvc/rmm-agent.exe" 8664
  fake_pe "$1/aarch64-pc-windows-msvc/rmm-agent.exe" aa64
}
finalize_win() { sh "$scripts/finalize.sh" "$1" "$root/Cargo.toml" > "$work/finalize.log" 2>&1; }
manifest_field() { node -e 'const m=require(process.argv[1]); console.log(process.argv[2]==="files" ? m.files.map((f)=>f.signed).join(",") : m[process.argv[2]])' "$1/manifest.json" "$2"; }

win_dist "$work/win-nu"
check "Windows sans signature : manifeste et fichiers signed: false" \
  'finalize_win "$work/win-nu" && [ "$(manifest_field "$work/win-nu" signed)" = false ] && [ "$(manifest_field "$work/win-nu" files)" = false,false ]'
# Fausse signature : un marqueur ajouté en fin de fichier ; fausse vérification : le marqueur est là.
printf '%s\n' 'for f do :; done; printf signe >> "$f"' > "$work/sign.sh"
printf '%s\n' 'for f do :; done; [ "$(tail -c 5 "$f")" = signe ]' > "$work/verify.sh"
win_dist "$work/win-sans-verif"
check "Windows : SIGN_COMMAND sans VERIFY_COMMAND refusé, aucun manifeste" \
  '! SIGN_COMMAND="sh $work/sign.sh" finalize_win "$work/win-sans-verif" && [ ! -e "$work/win-sans-verif/manifest.json" ]'
win_dist "$work/win-verif-ko"
check "Windows : signature refusée par VERIFY_COMMAND, aucun manifeste" \
  '! SIGN_COMMAND="sh $work/sign.sh" VERIFY_COMMAND=false finalize_win "$work/win-verif-ko" && [ ! -e "$work/win-verif-ko/manifest.json" ]'
win_dist "$work/win-signe"
check "Windows : signé puis vérifié, manifeste et fichiers signed: true" \
  'SIGN_COMMAND="sh $work/sign.sh" VERIFY_COMMAND="sh $work/verify.sh" finalize_win "$work/win-signe" && [ "$(manifest_field "$work/win-signe" signed)" = true ] && [ "$(manifest_field "$work/win-signe" files)" = true,true ]'
check "Linux : SIGN_COMMAND sans VERIFY_COMMAND refusé" \
  '! SIGN_COMMAND=true sh "$root/build/agent-linux/finalize.sh" "$work/linux-vide" "$root/Cargo.toml" 2> "$work/linux.err" && grep -q VERIFY_COMMAND "$work/linux.err"'
# Linux : la signature couvre les binaires de mise à jour ET les paquets (l'ancienne étape ne signait
# que les paquets). Contrôle du script : les deux listes passent dans la même boucle de signature.
check "Linux : binaires de mise à jour et paquets signés par la même boucle" \
  'grep -q "for file in \$binaries \$packages; do" "$root/build/agent-linux/finalize.sh"'
check "macOS : SIGN_COMMAND sans VERIFY_COMMAND refusé" \
  '! SIGN_COMMAND=true sh "$root/build/agent-macos/finalize.sh" "$work/mac-vide" "$root/Cargo.toml" /dev/null 2> "$work/mac.err" && grep -q VERIFY_COMMAND "$work/mac.err"'
for dockerfile in agent-windows agent-linux agent-macos; do
  check "$dockerfile : aucune commande de signature en argument de construction" \
    '! grep -Eq "^ARG (SIGN|VERIFY)_COMMAND" "$root/build/$dockerfile/Dockerfile"'
done

[ "$failures" = 0 ] || { echo "$failures échec(s)" >&2; exit 1; }
echo "scripts de construction de l'agent Windows : tout est vert"
