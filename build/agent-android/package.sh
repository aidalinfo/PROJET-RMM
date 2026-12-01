#!/bin/sh
# Dernière étape de la construction de l'agent Android (build/agent-android/Dockerfile) :
#   1. version (workspace Cargo) et versionCode dérivé : M*1000000 + m*1000 + p ;
#   2. clé de signature : celle de PRODUCTION si les secrets BuildKit android_signing_keystore (PKCS12
#      en base64) et android_signing_password sont fournis ; sinon une clé de DÉBOGAGE jetable,
#      générée ici, et un APK nommé « -debug-NON-PUBLIABLE » (ADR 0020 : jamais publié par le
#      serveur, il ne pourrait pas être mis à jour par un APK de production) ;
#   3. APK assemblé par android/build.sh (sans Gradle) ;
#   4. contrôles : signataire (refus d'un magasin dont le certificat n'est pas celui attendu,
#      SIGNING_CERT_SHA256), nom de paquet et versions, deux ABI présentes, segments ELF alignés
#      sur 16 Ko (téléphones à pages de 16 Ko, Android 15+) ;
#   5. manifeste manifest.json (version, versionCode, commit, signature, publiable ou non, taille et
#      SHA-256 de l'APK).
# Aucun secret en argument de commande (S11) : mots de passe lus dans des fichiers.
#
# Usage : GIT_COMMIT=… SIGNING_CERT_SHA256=… ANDROID_JAR=… BUILD_TOOLS=… READELF=… \
#         package.sh <sortie> <Cargo.toml du workspace> <jniLibs>
set -eu

out=$1
workspace_manifest=$2
jni=$3
commit=${GIT_COMMIT:-unknown}
secrets=${SIGNING_SECRETS_DIR:-/run/secrets}
expected=$(printf '%s' "${SIGNING_CERT_SHA256:-}" | tr -d ': \n' | tr 'A-F' 'a-f')
package_name=fr.aidalinfo.rmm.agent
abis="arm64-v8a x86_64"
: "${ANDROID_JAR:?}" "${BUILD_TOOLS:?}" "${READELF:?}"

fail() { echo "$*" >&2; exit 1; }

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$workspace_manifest" | head -n 1)
[ -n "$version" ] || fail "version introuvable dans $workspace_manifest"
core=${version%%[-+]*}
major=${core%%.*}
rest=${core#*.}
minor=${rest%%.*}
patch=${rest#*.}
for part in "$major" "$minor" "$patch"; do
  case "$part" in
    ''|*[!0-9]*) fail "version $version : X.Y.Z attendu" ;;
  esac
done
if [ "$minor" -ge 1000 ] || [ "$patch" -ge 1000 ]; then
  fail "version $version : mineure et correctif < 1000"
fi
version_code=$((major * 1000000 + minor * 1000 + patch))
[ "$version_code" -gt 0 ] || fail "versionCode nul"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ -s "$secrets/android_signing_keystore" ] && [ -s "$secrets/android_signing_password" ]; then
  flavor=release
  base64 -d < "$secrets/android_signing_keystore" > "$work/release.p12" \
    || fail "magasin de signature illisible (PKCS12 en base64 attendu)"
  keystore=$work/release.p12
  pass_file=$secrets/android_signing_password
  name="rmm-agent-$version.apk"
  echo "signature par la clé de PRODUCTION (secrets présents)"
else
  flavor=debug
  echo "secrets de signature absents : APK de DÉBOGAGE, clé jetable, jamais publié (ADR 0020)"
  head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > "$work/pass"
  keytool -genkeypair -keystore "$work/debug.p12" -storetype PKCS12 -storepass:file "$work/pass" \
    -alias debug -keyalg RSA -keysize 3072 -validity 3650 \
    -dname "CN=rmm-agent debug NON PUBLIABLE" > "$work/keytool.log" 2>&1 \
    || { cat "$work/keytool.log" >&2; fail "clé de débogage non générée"; }
  keystore=$work/debug.p12
  pass_file=$work/pass
  name="rmm-agent-$version-debug-NON-PUBLIABLE.apk"
fi

mkdir -p "$out/apk"
apk="$out/apk/$name"
JNI_LIBS="$jni" VERSION_NAME="$version" VERSION_CODE="$version_code" FLAVOR="$flavor" \
  KEYSTORE="$keystore" KEYSTORE_PASS_FILE="$pass_file" APK="$apk" OUT="$work/build" \
  sh android/build.sh

# Signataire.
signer=$("$BUILD_TOOLS/apksigner" verify --print-certs "$apk" \
  | sed -n 's/^Signer #1 certificate SHA-256 digest: //p' | tr -d ': ' | tr 'A-F' 'a-f')
[ -n "$signer" ] || fail "APK sans signataire"
if [ "$flavor" = release ]; then
  if [ -n "$expected" ]; then
    [ "$signer" = "$expected" ] \
      || fail "clé de signature différente de celle attendue ($signer, attendu $expected) : refus"
  else
    echo "ATTENTION : aucune empreinte attendue (build/agent-android/signing-cert.sha256 vide)"
  fi
fi

# Paquet, versions, ABI, alignement des bibliothèques.
"$BUILD_TOOLS/aapt2" dump badging "$apk" > "$work/badging.txt"
grep -q "^package: name='$package_name' versionCode='$version_code' versionName='$version'" "$work/badging.txt" \
  || { head -n 1 "$work/badging.txt" >&2; fail "nom de paquet ou versions inattendus"; }
unzip -l "$apk" > "$work/listing.txt"
for abi in $abis; do
  grep -q " lib/$abi/librmm_agent_android.so$" "$work/listing.txt" || fail "bibliothèque $abi absente de l'APK"
  "$READELF" -lW "$jni/$abi/librmm_agent_android.so" > "$work/elf.txt"
  if awk '$1 == "LOAD" && $NF != "0x4000" { bad = 1 } END { exit !bad }' "$work/elf.txt"; then
    cat "$work/elf.txt" >&2
    fail "$abi : segments non alignés sur 16 Ko"
  fi
done
grep -q " classes.dex$" "$work/listing.txt" || fail "classes.dex absent de l'APK"

size=$(wc -c < "$apk" | tr -d ' ')
sha=$(sha256sum "$apk" | cut -d' ' -f1)
publishable=false
[ "$flavor" = release ] && publishable=true

cat > "$out/manifest.json" <<JSON
{
  "product": "rmm-agent-android",
  "package": "$package_name",
  "version": "$version",
  "version_code": $version_code,
  "commit": "$commit",
  "min_sdk": 29,
  "target_sdk": 34,
  "abis": ["arm64-v8a", "x86_64"],
  "signing": "$flavor",
  "signer_sha256": "$signer",
  "publishable": $publishable,
  "files": [
    {"name": "$name", "path": "apk/$name", "kind": "apk", "arch": "universal", "size": $size, "sha256": "$sha", "signing": "$flavor"}
  ]
}
JSON
cat "$out/manifest.json"
