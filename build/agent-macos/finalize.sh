#!/bin/sh
# Dernière étape de la construction de l'agent macOS (Dockerfile) :
#   1. contrôle de chaque binaire fin (x86_64, arm64) : en-tête Mach-O 64 bits de sa cible (magic
#      cffaedfe, cputype 0x01000007 x86_64 / 0x0100000c arm64), bibliothèques liées (uniquement des
#      bibliothèques système de /usr/lib, AUCUN framework), version minimale de macOS
#      (LC_BUILD_VERSION) au plus DEPLOYMENT_TARGET, signature ad hoc présente sur arm64
#      (LC_CODE_SIGNATURE : sans elle, macOS sur Apple Silicon tue le binaire au lancement) ;
#   2. contrôle du binaire universel : en-tête fat (cafebabe), deux architectures, x86_64 et arm64 ;
#   3. signature si SIGN_COMMAND est défini (certificat interne : build/agent-macos/sign.sh, posé par le
#      Dockerfile quand les secrets de signature sont fournis, ADR 0017), puis vérification par
#      VERIFY_COMMAND, obligatoire avec elle (verify.sh pour le certificat interne, issue #39) ; notarisation si
#      NOTARIZE_COMMAND est défini (désactivée : pas de Developer ID) ;
#   4. archive rmm-agent-macos-<version>.tar.gz (binaire universel, install.sh et, À LA RACINE de l'archive, le
#      dossier de licences : LICENSE, NOTICE, COPYRIGHT.txt, SOURCE.txt, THIRD-PARTY-NOTICES.txt, issue #257) ;
#   5. manifeste manifest.json (chemin, type, architecture, taille, SHA-256 ; version, commit ;
#      signature : `signed`, `signing` = internal | custom | none, empreinte du certificat interne),
#      calculé APRÈS la signature.
# Usage : SIGN_COMMAND=… VERIFY_COMMAND=… SIGNING=… SIGNING_CERT_SHA1=… NOTARIZE_COMMAND=… GIT_COMMIT=… \
#         DEPLOYMENT_TARGET=13.0 \
#         finalize.sh <sortie> <Cargo.toml du workspace> <install.sh> <dossier de licences>
set -eu

out=$1
workspace_manifest=$2
install_script=$3
licenses_dir=${4:-}
licence_files="LICENSE NOTICE COPYRIGHT.txt SOURCE.txt THIRD-PARTY-NOTICES.txt"
commit=${GIT_COMMIT:-unknown}
sign_command=${SIGN_COMMAND:-}
verify_command=${VERIFY_COMMAND:-}
notarize_command=${NOTARIZE_COMMAND:-}
signing=${SIGNING:-none}
signing_cert_sha1=${SIGNING_CERT_SHA1:-}
deployment_target=${DEPLOYMENT_TARGET:-13.0}

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$workspace_manifest" | head -n 1)
[ -n "$version" ] || { echo "version introuvable dans $workspace_manifest" >&2; exit 1; }

fail() { echo "$*" >&2; exit 1; }

if [ -n "$sign_command" ] && [ -z "$verify_command" ]; then
  fail "SIGN_COMMAND sans VERIFY_COMMAND : une signature non vérifiée n'est jamais déclarée (issue #39)"
fi

# Octets bruts en hexadécimal, sans espace : hex <fichier> <décalage> <longueur>.
hex() { od -An -t x1 -j "$2" -N "$3" "$1" | tr -d ' \n'; }

# Vrai si la version $1 est au plus $2.
version_le() {
  [ "$(printf '%s\n%s\n' "$1" "$2" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)" = "$2" ]
}

check_thin() {
  file=$1 expected_cpu=$2 arch=$3
  [ "$(hex "$file" 0 4)" = "cffaedfe" ] || fail "$file : pas un Mach-O 64 bits petit-boutiste"
  cpu=$(hex "$file" 4 4)
  [ "$cpu" = "$expected_cpu" ] || fail "$file : cputype $cpu, attendu $expected_cpu ($arch)"
  headers=$(llvm-objdump --macho --private-headers "$file")
  dylibs=$(llvm-objdump --macho --dylibs-used "$file" | sed -n '2,$p' | sed 's/^[[:space:]]*//; s/ (compatibility.*//')
  echo "$file ($arch) : bibliothèques liées :"
  echo "$dylibs" | sed 's/^/    /'
  echo "$dylibs" | grep -q '^/usr/lib/libSystem.B.dylib$' || fail "$file : libSystem absente ?"
  if echo "$dylibs" | grep -v '^/usr/lib/' | grep -q .; then
    fail "$file : bibliothèque hors de /usr/lib (framework ?) : refusé"
  fi
  if echo "$dylibs" | grep -q '\.framework/'; then
    fail "$file : framework lié : refusé (rien d'autre que les bibliothèques système)"
  fi
  minos=$(echo "$headers" | sed -n '/cmd LC_BUILD_VERSION/,/ntools/s/^[[:space:]]*minos[[:space:]]*\([0-9.]*\).*/\1/p' | head -n 1)
  [ -n "$minos" ] || fail "$file : LC_BUILD_VERSION absent"
  version_le "$minos" "$deployment_target" \
    || fail "$file : macOS $minos minimum exigé, au-delà de $deployment_target"
  # macOS n'exige une signature (ad hoc au moins) que des binaires arm64 ; zig ne la pose que pour
  # eux. Un binaire x86_64 sans signature se lance sur un Mac Intel (et sous Rosetta).
  if echo "$headers" | grep -q 'cmd LC_CODE_SIGNATURE'; then
    signature="signature ad hoc de l'éditeur de liens présente"
  elif [ "$arch" = arm64 ]; then
    fail "$file : pas de signature ad hoc (LC_CODE_SIGNATURE) : refusé par macOS sur Apple Silicon"
  else
    signature="sans signature (non exigée pour x86_64)"
  fi
  echo "$file : Mach-O $arch, macOS $minos minimum, $signature"
}

entries=""
add_entry() {
  if [ -z "$entries" ]; then entries=$1; else entries="$entries,
$1"; fi
}

describe() {
  path=$1 kind=$2 arch=$3 file_signed=$4 file_notarized=$5
  size=$(wc -c < "$out/$path" | tr -d ' ')
  sha=$(sha256sum "$out/$path" | cut -d' ' -f1)
  echo "$path : $size octets, sha256 $sha"
  add_entry "$(printf '    {"name": "%s", "path": "%s", "kind": "%s", "arch": "%s", "size": %s, "sha256": "%s", "signed": %s, "notarized": %s}' \
    "$(basename "$path")" "$path" "$kind" "$arch" "$size" "$sha" "$file_signed" "$file_notarized")"
}

x86="$out/bin/x86_64-apple-darwin/rmm-agent"
arm="$out/bin/aarch64-apple-darwin/rmm-agent"
universal="$out/bin/universal-apple-darwin/rmm-agent"
check_thin "$x86" 07000001 x86_64
check_thin "$arm" 0c000001 arm64

[ "$(hex "$universal" 0 4)" = "cafebabe" ] || fail "$universal : pas un binaire universel (fat)"
[ "$(hex "$universal" 4 4)" = "00000002" ] || fail "$universal : deux architectures attendues"
archs=$(llvm-lipo -archs "$universal")
case " $archs " in
  *" x86_64 "*) ;;
  *) fail "$universal : x86_64 absent ($archs)" ;;
esac
case " $archs " in
  *" arm64 "*) ;;
  *) fail "$universal : arm64 absent ($archs)" ;;
esac
echo "$universal : binaire universel ($archs)"
# Le binaire se distribue aussi nu (publié sans l'archive) : licence et notices y sont embarquées (issue #257).
if ! grep -aq 'GNU AFFERO GENERAL PUBLIC LICENSE' "$universal" \
  || ! grep -aq 'NOTICES-TIERCES (composants Rust)' "$universal"; then
  fail "$universal : licence ou notices tierces non embarquées (issue #257)"
fi
for file in $licence_files; do
  [ -s "$licenses_dir/$file" ] || fail "$licenses_dir/$file absent ou vide (issue #257)"
done

signed=false
notarized=false
if [ -z "$sign_command" ]; then
  echo "signature DÉSACTIVÉE (secrets de signature absents, ADR 0017) : binaire NON signé, SIGN_COMMAND vide"
  signing=none
  signing_cert_sha1=""
else
  before=$(sha256sum "$universal" | cut -d' ' -f1)
  echo "signature de $universal"
  sh -c "$sign_command \"\$1\"" sign "$universal"
  after=$(sha256sum "$universal" | cut -d' ' -f1)
  [ "$before" != "$after" ] || fail "$universal : SIGN_COMMAND n'a pas modifié le binaire"
  echo "vérification de la signature de $universal"
  sh -c "$verify_command \"\$1\"" verify "$universal" || fail "$universal : VERIFY_COMMAND a refusé la signature"
  signed=true
fi
if [ -z "$notarize_command" ]; then
  echo "notarisation DÉSACTIVÉE (pas de Developer ID, ADR 0017) : binaire NON notarisé, NOTARIZE_COMMAND vide"
else
  [ "$signed" = true ] || fail "NOTARIZE_COMMAND sans SIGN_COMMAND : Apple ne notarise qu'un binaire signé"
  echo "notarisation de $universal"
  sh -c "$notarize_command \"\$1\"" notarize "$universal"
  notarized=true
fi

# Archive : binaire universel et script d'installation, propriétaire root, dates fixées au commit.
name="rmm-agent-macos-$version"
staging=$(mktemp -d)
mkdir -p "$staging/$name" "$out/archives"
install -m 0755 "$universal" "$staging/$name/rmm-agent"
install -m 0755 "$install_script" "$staging/$name/install.sh"
for file in $licence_files; do
  install -m 0644 "$licenses_dir/$file" "$staging/$name/$file"
done
epoch=${SOURCE_DATE_EPOCH:-0}
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" \
  -C "$staging" -czf "$out/archives/$name.tar.gz" "$name"
rm -rf "$staging"
listing=$(tar -tzvf "$out/archives/$name.tar.gz")
echo "$listing"
echo "$listing" | grep -q "^-rwxr-xr-x 0/0 .* $name/rmm-agent$" || fail "archive : binaire absent ou non exécutable"
echo "$listing" | grep -q "^-rwxr-xr-x 0/0 .* $name/install.sh$" || fail "archive : install.sh absent"
for file in $licence_files; do
  echo "$listing" | grep -q "^-rw-r--r-- 0/0 .* $name/$file$" || fail "archive : $file absent de la racine (issue #257)"
done

# Les binaires fins ne sont jamais signés ni notarisés : seul l'universel est distribué.
describe bin/x86_64-apple-darwin/rmm-agent binary x86_64 false false
describe bin/aarch64-apple-darwin/rmm-agent binary aarch64 false false
describe bin/universal-apple-darwin/rmm-agent binary universal "$signed" "$notarized"
describe "archives/$name.tar.gz" archive universal "$signed" "$notarized"

cat > "$out/manifest.json" <<JSON
{
  "product": "rmm-agent-macos",
  "version": "$version",
  "commit": "$commit",
  "macos_deployment_target": "$deployment_target",
  "signed": $signed,
  "signing": "$signing",
  "signing_certificate_sha1": "$signing_cert_sha1",
  "notarized": $notarized,
  "files": [
$entries
  ]
}
JSON
cat "$out/manifest.json"
