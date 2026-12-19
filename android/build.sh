#!/bin/sh
# Assemble l'agent Android SANS Gradle, avec les outils du SDK (build-tools) : aapt2, javac, d8, puis
#   - voie « serveur » (DISTRIBUTION=server) : APK aligné (zipalign) et signé (apksigner), servi par
#     notre serveur et mis à jour par la console ;
#   - voie Google Play (DISTRIBUTION=play) : Android App Bundle (aapt2 --proto-format, bundletool
#     build-bundle) signé par jarsigner, sans auto-mise à jour (ADR 0020, 03/12/2026).
# Appelé par build/agent-android/package.sh dans l'image de construction
# (build/agent-android/Dockerfile) ; jamais sur un poste de développeur (CLAUDE.md).
#
# Entrées (variables d'environnement, toutes obligatoires sauf OUT) :
#   ANDROID_JAR         platforms/android-36/android.jar
#   BUILD_TOOLS         répertoire build-tools/36.0.0
#   JNI_LIBS            répertoire <abi>/librmm_agent_android.so (sortie de cargo-ndk)
#   VERSION_NAME        version du workspace Cargo (annoncée aussi par le cœur Rust)
#   VERSION_CODE        entier croissant dérivé de la version (le même pour les deux voies)
#   FLAVOR              release | debug (affiché dans l'application)
#   DISTRIBUTION        server | play
#   KEYSTORE            magasin PKCS12 de la clé de signature (une seule clé)
#   KEYSTORE_PASS_FILE  fichier contenant son mot de passe (jamais en argument : S11)
#   OUTPUT              chemin de l'APK (server) ou de l'AAB (play) signé produit
#   KEY_ALIAS           alias de la clé dans le magasin (play : jarsigner l'exige)
#   BUNDLETOOL          bundletool.jar (play)
#   LICENSES_DIR        répertoire des textes de licence (issue #257), produit par la chaîne de
#                       construction : exactement LICENSE, NOTICE, COPYRIGHT.txt, SOURCE.txt et
#                       THIRD-PARTY-NOTICES.txt. Copiés tels quels dans assets/licences/ de l'APK ET de
#                       l'AAB (base/assets/licences/) ; l'écran LicenceActivity les affiche.
#   OUT                 répertoire de travail (défaut : android/build)
set -eu

here=$(cd "$(dirname "$0")" && pwd)
: "${ANDROID_JAR:?}" "${BUILD_TOOLS:?}" "${JNI_LIBS:?}" "${VERSION_NAME:?}" "${VERSION_CODE:?}"
: "${FLAVOR:?}" "${DISTRIBUTION:?}" "${KEYSTORE:?}" "${KEYSTORE_PASS_FILE:?}" "${OUTPUT:?}"
: "${LICENSES_DIR:?}"
out=${OUT:-$here/build}
min_sdk=29
target_sdk=36

# Licence AGPL-3.0 et notices : sans les cinq fichiers, pas d'artefact (l'application contient du code AGPL).
licence_files="LICENSE NOTICE COPYRIGHT.txt SOURCE.txt THIRD-PARTY-NOTICES.txt"
for f in $licence_files; do
  [ -s "$LICENSES_DIR/$f" ] || { echo "LICENSES_DIR : $f absent ou vide ($LICENSES_DIR)" >&2; exit 1; }
done

case "$FLAVOR" in
  release|debug) ;;
  *) echo "FLAVOR inconnu : $FLAVOR" >&2; exit 1 ;;
esac
case "$DISTRIBUTION" in
  server) ;;
  play) : "${KEY_ALIAS:?}" "${BUNDLETOOL:?}" ;;
  *) echo "DISTRIBUTION inconnue : $DISTRIBUTION" >&2; exit 1 ;;
esac

rm -rf "$out"
mkdir -p "$out/res" "$out/gen" "$out/classes" "$out/dex" "$out/stage/lib" "$out/stage/assets/licences"
for f in $licence_files; do
  cp "$LICENSES_DIR/$f" "$out/stage/assets/licences/$f"
done

# Manifeste : la voie Google Play perd ce qui ne sert qu'à l'auto-mise à jour (permission
# REQUEST_INSTALL_PACKAGES, InstallReceiver), entre les marqueurs « distribution-serveur ».
if [ "$DISTRIBUTION" = play ]; then
  sed '/<!-- distribution-serveur -->/,/<!-- \/distribution-serveur -->/d' "$here/AndroidManifest.xml" \
    > "$out/AndroidManifest.xml"
  if grep -q 'REQUEST_INSTALL_PACKAGES\|InstallReceiver' "$out/AndroidManifest.xml"; then
    echo "manifeste Google Play : auto-mise à jour encore déclarée" >&2; exit 1
  fi
else
  cp "$here/AndroidManifest.xml" "$out/AndroidManifest.xml"
fi

# Ressources, plus la saveur et la voie de distribution (l'application signale une version de
# débogage et, distribuée par Google Play, ne propose pas les mises à jour de la console).
cp -R "$here/res/." "$out/res/"
cat > "$out/res/values/build.xml" <<XML
<?xml version="1.0" encoding="utf-8"?>
<resources>
    <string name="build_flavor" translatable="false">$FLAVOR</string>
    <string name="build_distribution" translatable="false">$DISTRIBUTION</string>
</resources>
XML

"$BUILD_TOOLS/aapt2" compile --dir "$out/res" -o "$out/res.zip"
proto=""
[ "$DISTRIBUTION" = play ] && proto="--proto-format"
# shellcheck disable=SC2086 # $proto : option absente ou unique, sans espace.
"$BUILD_TOOLS/aapt2" link -I "$ANDROID_JAR" --manifest "$out/AndroidManifest.xml" $proto \
  --java "$out/gen" --min-sdk-version "$min_sdk" --target-sdk-version "$target_sdk" \
  --version-code "$VERSION_CODE" --version-name "$VERSION_NAME" \
  -o "$out/linked.zip" "$out/res.zip"

# Java 8 (désucré par d8) contre android.jar ; avertissements affichés (dépréciations exclues :
# les appels dépréciés sont gardés pour les versions anciennes d'Android, marqués @SuppressWarnings).
find "$here/src" "$out/gen" -name '*.java' > "$out/sources.txt"
javac -source 8 -target 8 -encoding UTF-8 -Xlint:all,-options,-deprecation \
  -bootclasspath "$ANDROID_JAR:$BUILD_TOOLS/core-lambda-stubs.jar" \
  -d "$out/classes" "@$out/sources.txt"
(cd "$out/classes" && zip -q -r -X "$out/classes.jar" .)
"$BUILD_TOOLS/d8" --release --lib "$ANDROID_JAR" --min-api "$min_sdk" --output "$out/dex" "$out/classes.jar"

# Bibliothèques natives : lib/<abi>/librmm_agent_android.so (extraites à l'installation,
# android:extractNativeLibs="true").
cp -R "$JNI_LIBS/." "$out/stage/lib/"
for so in "$out"/stage/lib/*/librmm_agent_android.so; do
  [ -f "$so" ] || { echo "aucune bibliothèque native dans $JNI_LIBS" >&2; exit 1; }
done

if [ "$DISTRIBUTION" = server ]; then
  cp "$out/linked.zip" "$out/app.apk"
  (cd "$out/dex" && zip -q -X "$out/app.apk" classes.dex)
  (cd "$out/stage" && zip -q -r -X "$out/app.apk" lib assets)
  "$BUILD_TOOLS/zipalign" -f -p 4 "$out/app.apk" "$out/aligned.apk"
  "$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-type PKCS12 --ks-pass "file:$KEYSTORE_PASS_FILE" \
    --out "$OUTPUT" "$out/aligned.apk"
  "$BUILD_TOOLS/apksigner" verify --verbose "$OUTPUT"
else
  # Module « base » au format des bundles : manifest/, dex/, lib/, res/ et resources.pb.
  mkdir -p "$out/base/manifest" "$out/base/dex"
  (cd "$out/base" && unzip -q "$out/linked.zip")
  mv "$out/base/AndroidManifest.xml" "$out/base/manifest/AndroidManifest.xml"
  cp "$out/dex/classes.dex" "$out/base/dex/classes.dex"
  cp -R "$out/stage/lib" "$out/base/lib"
  # Licence et notices : base/assets/licences/ (relus par AssetManager comme dans l'APK).
  cp -R "$out/stage/assets" "$out/base/assets"
  (cd "$out/base" && zip -q -r -X "$out/base.zip" .)
  # Bibliothèques compressées et extraites à l'installation, comme dans l'APK (extractNativeLibs).
  printf '%s\n' '{"optimizations": {"uncompressNativeLibraries": {"enabled": false}}}' > "$out/BundleConfig.json"
  java -jar "$BUNDLETOOL" build-bundle --modules="$out/base.zip" --config="$out/BundleConfig.json" \
    --output="$out/unsigned.aab"
  # Signature v1 (JAR) : seule signature d'un AAB. Mot de passe lu dans un fichier (S11).
  jarsigner -keystore "$KEYSTORE" -storetype PKCS12 -storepass:file "$KEYSTORE_PASS_FILE" \
    -keypass:file "$KEYSTORE_PASS_FILE" -digestalg SHA-256 -signedjar "$OUTPUT" \
    "$out/unsigned.aab" "$KEY_ALIAS" > "$out/jarsigner.log" 2>&1 \
    || { cat "$out/jarsigner.log" >&2; echo "AAB non signé" >&2; exit 1; }
  java -jar "$BUNDLETOOL" validate --bundle="$OUTPUT" > /dev/null
fi
echo "$OUTPUT"
