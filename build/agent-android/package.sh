#!/bin/sh
# Dernière étape de la construction de l'agent Android (build/agent-android/Dockerfile) :
#   1. version (workspace Cargo) et versionCode dérivé : M*1000000 + m*1000 + p ;
#   2. clé de signature : celle de PRODUCTION si les secrets BuildKit android_signing_keystore (PKCS12
#      en base64) et android_signing_password sont fournis ; sinon une clé de DÉBOGAGE jetable,
#      générée ici, et un APK nommé « -debug-NON-PUBLIABLE » (ADR 0020 : jamais publié par le
#      serveur, il ne pourrait pas être mis à jour par un APK de production) ;
#   3. par android/build.sh (sans Gradle), avec la même clé et le même versionCode :
#      - l'APK de la voie « serveur » (servi par notre serveur, mis à jour par la console) ;
#      - l'AAB de la voie Google Play (sans auto-mise à jour, ADR 0020 du 03/12/2026) ;
#   4. contrôles : signataire (refus d'un magasin dont le certificat n'est pas celui attendu,
#      SIGNING_CERT_SHA256), nom de paquet, versions et targetSdk, deux ABI présentes, segments ELF
#      alignés sur 16 Ko (téléphones à pages de 16 Ko, Android 15+) ; pour l'AAB, `bundletool
#      validate`, manifeste sans auto-mise à jour, et APK universel généré par bundletool vérifié
#      comme l'APK ;
#      licence AGPL (issue #257) : l'APK, l'AAB et l'APK universel contiennent les cinq fichiers
#      assets/licences/ (base/assets/licences/ pour l'AAB), et LICENSE y est identique à celui du dépôt ;
#   5. manifeste manifest.json (version, versionCode, commit, signature, publiable ou non, taille et
#      SHA-256 de l'APK et de l'AAB ; seul l'APK se publie sur le serveur).
# Aucun secret en argument de commande (S11) : mots de passe lus dans des fichiers.
#
# Entrée : LICENSES_DIR (LICENSE, NOTICE, COPYRIGHT.txt, SOURCE.txt, THIRD-PARTY-NOTICES.txt), produit par
# l'image de construction ; LICENSE_REPO (défaut : LICENSE à la racine du dépôt) sert de référence.
#
# Usage : GIT_COMMIT=… SIGNING_CERT_SHA256=… ANDROID_JAR=… BUILD_TOOLS=… READELF=… BUNDLETOOL=… \
#         package.sh <sortie> <Cargo.toml du workspace> <jniLibs>
set -eu

out=$1
workspace_manifest=$2
jni=$3
commit=${GIT_COMMIT:-unknown}
secrets=${SIGNING_SECRETS_DIR:-/run/secrets}
expected=$(printf '%s' "${SIGNING_CERT_SHA256:-}" | tr -d ': \n' | tr 'A-F' 'a-f')
package_name=fr.pulsemyit.rmm
abis="arm64-v8a x86_64"
target_sdk=36
licence_files="LICENSE NOTICE COPYRIGHT.txt SOURCE.txt THIRD-PARTY-NOTICES.txt"
repo_license=${LICENSE_REPO:-LICENSE}
: "${LICENSES_DIR:?}" "${ANDROID_JAR:?}" "${BUILD_TOOLS:?}" "${READELF:?}" "${BUNDLETOOL:?}"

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
  name="rmm-agent-$version"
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
  name="rmm-agent-$version-debug-NON-PUBLIABLE"
fi

# Alias de l'unique clé du magasin (jarsigner et bundletool l'exigent ; apksigner la trouve seul).
keytool -list -keystore "$keystore" -storetype PKCS12 -storepass:file "$pass_file" > "$work/keys.txt" 2>&1 \
  || { cat "$work/keys.txt" >&2; fail "magasin de signature illisible"; }
[ "$(grep -c 'PrivateKeyEntry' "$work/keys.txt")" -eq 1 ] || fail "le magasin doit contenir une seule clé"
alias=$(sed -n '/PrivateKeyEntry/s/, .*//p' "$work/keys.txt")
[ -n "$alias" ] || fail "alias de la clé introuvable"

mkdir -p "$out/apk" "$out/aab"
apk="$out/apk/$name.apk"
aab="$out/aab/$name.aab"
LICENSES_DIR="$LICENSES_DIR" JNI_LIBS="$jni" VERSION_NAME="$version" VERSION_CODE="$version_code" FLAVOR="$flavor" \
  DISTRIBUTION=server KEYSTORE="$keystore" KEYSTORE_PASS_FILE="$pass_file" OUTPUT="$apk" \
  OUT="$work/build-server" sh android/build.sh
LICENSES_DIR="$LICENSES_DIR" JNI_LIBS="$jni" VERSION_NAME="$version" VERSION_CODE="$version_code" FLAVOR="$flavor" \
  DISTRIBUTION=play KEYSTORE="$keystore" KEYSTORE_PASS_FILE="$pass_file" OUTPUT="$aab" \
  KEY_ALIAS="$alias" OUT="$work/build-play" sh android/build.sh

# Signataire attendu (production seulement : la clé de débogage change à chaque construction).
check_signer() {
  [ -n "$2" ] || fail "$1 sans signataire"
  if [ "$flavor" = release ]; then
    if [ -n "$expected" ]; then
      [ "$2" = "$expected" ] \
        || fail "$1 : clé de signature différente de celle attendue ($2, attendu $expected) : refus"
    else
      echo "ATTENTION : aucune empreinte attendue (build/agent-android/signing-cert.sha256 vide)"
    fi
  fi
}

apk_signer() {
  "$BUILD_TOOLS/apksigner" verify --print-certs "$1" \
    | sed -n 's/^Signer #1 certificate SHA-256 digest: //p' | tr -d ': ' | tr 'A-F' 'a-f'
}

# Paquet, versions, targetSdk, ABI d'un APK ; $3 : « play » si l'auto-mise à jour doit en être absente.
check_apk() {
  "$BUILD_TOOLS/aapt2" dump badging "$2" > "$work/badging.txt"
  grep -q "^package: name='$package_name' versionCode='$version_code' versionName='$version'" "$work/badging.txt" \
    || { head -n 1 "$work/badging.txt" >&2; fail "$1 : nom de paquet ou versions inattendus"; }
  grep -q "^targetSdkVersion:'$target_sdk'$" "$work/badging.txt" || fail "$1 : targetSdk $target_sdk attendu"
  if grep -q "REQUEST_INSTALL_PACKAGES" "$work/badging.txt"; then
    [ "$3" = server ] || fail "$1 : la voie Google Play ne doit pas demander REQUEST_INSTALL_PACKAGES"
  else
    [ "$3" = play ] || fail "$1 : la voie serveur doit demander REQUEST_INSTALL_PACKAGES"
  fi
  unzip -l "$2" > "$work/listing.txt"
  for abi in $abis; do
    grep -q " lib/$abi/librmm_agent_android.so$" "$work/listing.txt" || fail "$1 : bibliothèque $abi absente"
  done
  grep -q " classes.dex$" "$work/listing.txt" || fail "$1 : classes.dex absent"
}

# Licence AGPL-3.0 et notices (issue #257) : $1 libellé, $2 archive, $3 préfixe des assets dans l'archive
# (« assets » pour un APK, « base/assets » pour un AAB). Les cinq fichiers doivent y être, et LICENSE
# identique, octet pour octet, à celui du dépôt.
check_licences() {
  unzip -l "$2" > "$work/licences-listing.txt"
  for f in $licence_files; do
    grep -q " $3/licences/$f$" "$work/licences-listing.txt" || fail "$1 : $3/licences/$f absent"
    [ -n "$(unzip -p "$2" "$3/licences/$f")" ] || fail "$1 : $3/licences/$f vide"
  done
  unzip -p "$2" "$3/licences/LICENSE" > "$work/licence-extraite"
  cmp -s "$work/licence-extraite" "$repo_license" || fail "$1 : $3/licences/LICENSE différent de $repo_license"
  grep -c 'GNU AFFERO GENERAL PUBLIC LICENSE' "$work/licence-extraite" > /dev/null \
    || fail "$1 : $3/licences/LICENSE n'est pas l'AGPL"
}

# APK de la voie serveur.
signer=$(apk_signer "$apk")
check_signer APK "$signer"
check_apk APK "$apk" server
check_licences APK "$apk" assets

# AAB de la voie Google Play : signature JAR, manifeste, puis l'APK universel que bundletool en tire
# (ce que Google Play installerait, à la signature près si Play App Signing re-signe).
aab_signer=$(keytool -printcert -jarfile "$aab" | sed -n 's/^[[:space:]]*SHA256: //p' | head -n 1 \
  | tr -d ': ' | tr 'A-F' 'a-f')
check_signer AAB "$aab_signer"
[ "$aab_signer" = "$signer" ] || fail "AAB et APK signés par deux clés différentes"
java -jar "$BUNDLETOOL" validate --bundle="$aab" > /dev/null
check_licences AAB "$aab" base/assets
java -jar "$BUNDLETOOL" dump manifest --bundle="$aab" > "$work/aab-manifest.xml"
grep -q "package=\"$package_name\"" "$work/aab-manifest.xml" || fail "AAB : nom de paquet inattendu"
java -jar "$BUNDLETOOL" build-apks --bundle="$aab" --output="$work/universal.apks" --mode=universal \
  --ks="$keystore" --ks-pass="file:$pass_file" --ks-key-alias="$alias" --key-pass="file:$pass_file"
mkdir -p "$work/universal"
unzip -q "$work/universal.apks" universal.apk -d "$work/universal"
[ "$(apk_signer "$work/universal/universal.apk")" = "$signer" ] || fail "APK universel de l'AAB : signataire inattendu"
check_apk "APK universel de l'AAB" "$work/universal/universal.apk" play
check_licences "APK universel de l'AAB" "$work/universal/universal.apk" assets

# Alignement des bibliothèques (communes aux deux voies).
for abi in $abis; do
  "$READELF" -lW "$jni/$abi/librmm_agent_android.so" > "$work/elf.txt"
  if awk '$1 == "LOAD" && $NF != "0x4000" { bad = 1 } END { exit !bad }' "$work/elf.txt"; then
    cat "$work/elf.txt" >&2
    fail "$abi : segments non alignés sur 16 Ko"
  fi
done

size=$(wc -c < "$apk" | tr -d ' ')
sha=$(sha256sum "$apk" | cut -d' ' -f1)
aab_size=$(wc -c < "$aab" | tr -d ' ')
aab_sha=$(sha256sum "$aab" | cut -d' ' -f1)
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
  "target_sdk": $target_sdk,
  "abis": ["arm64-v8a", "x86_64"],
  "signing": "$flavor",
  "signer_sha256": "$signer",
  "publishable": $publishable,
  "files": [
    {"name": "$name.apk", "path": "apk/$name.apk", "kind": "apk", "distribution": "server", "arch": "universal", "size": $size, "sha256": "$sha", "signing": "$flavor"},
    {"name": "$name.aab", "path": "aab/$name.aab", "kind": "aab", "distribution": "play", "arch": "universal", "size": $aab_size, "sha256": "$aab_sha", "signing": "$flavor"}
  ]
}
JSON
cat "$out/manifest.json"
