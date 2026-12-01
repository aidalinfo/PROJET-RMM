#!/bin/sh
# Assemble l'APK de l'agent Android SANS Gradle, avec les outils du SDK (build-tools) : aapt2, javac,
# d8, zipalign, apksigner. Appelé par build/agent-android/package.sh dans l'image de construction
# (build/agent-android/Dockerfile) ; jamais sur un poste de développeur (CLAUDE.md).
#
# Entrées (variables d'environnement, toutes obligatoires sauf OUT) :
#   ANDROID_JAR         platforms/android-34/android.jar
#   BUILD_TOOLS         répertoire build-tools/34.0.0
#   JNI_LIBS            répertoire <abi>/librmm_agent_android.so (sortie de cargo-ndk)
#   VERSION_NAME        version du workspace Cargo (annoncée aussi par le cœur Rust)
#   VERSION_CODE        entier croissant dérivé de la version
#   FLAVOR              release | debug (affiché dans l'application)
#   KEYSTORE            magasin PKCS12 de la clé de signature (une seule clé)
#   KEYSTORE_PASS_FILE  fichier contenant son mot de passe (jamais en argument : S11)
#   APK                 chemin de l'APK signé produit
#   OUT                 répertoire de travail (défaut : android/build)
set -eu

here=$(cd "$(dirname "$0")" && pwd)
: "${ANDROID_JAR:?}" "${BUILD_TOOLS:?}" "${JNI_LIBS:?}" "${VERSION_NAME:?}" "${VERSION_CODE:?}"
: "${FLAVOR:?}" "${KEYSTORE:?}" "${KEYSTORE_PASS_FILE:?}" "${APK:?}"
out=${OUT:-$here/build}
min_sdk=29
target_sdk=34

case "$FLAVOR" in
  release|debug) ;;
  *) echo "FLAVOR inconnu : $FLAVOR" >&2; exit 1 ;;
esac

rm -rf "$out"
mkdir -p "$out/res" "$out/gen" "$out/classes" "$out/dex" "$out/stage/lib"

# Ressources, plus la saveur de construction (l'application signale une version de débogage).
cp -R "$here/res/." "$out/res/"
cat > "$out/res/values/build.xml" <<XML
<?xml version="1.0" encoding="utf-8"?>
<resources>
    <string name="build_flavor" translatable="false">$FLAVOR</string>
</resources>
XML

"$BUILD_TOOLS/aapt2" compile --dir "$out/res" -o "$out/res.zip"
"$BUILD_TOOLS/aapt2" link -I "$ANDROID_JAR" --manifest "$here/AndroidManifest.xml" \
  --java "$out/gen" --min-sdk-version "$min_sdk" --target-sdk-version "$target_sdk" \
  --version-code "$VERSION_CODE" --version-name "$VERSION_NAME" \
  -o "$out/unsigned.apk" "$out/res.zip"

# Java 8 (désucré par d8) contre android.jar ; avertissements affichés (dépréciations exclues :
# les appels dépréciés sont gardés pour les versions anciennes d'Android, marqués @SuppressWarnings).
find "$here/src" "$out/gen" -name '*.java' > "$out/sources.txt"
javac -source 8 -target 8 -encoding UTF-8 -Xlint:all,-options,-deprecation \
  -bootclasspath "$ANDROID_JAR:$BUILD_TOOLS/core-lambda-stubs.jar" \
  -d "$out/classes" "@$out/sources.txt"
(cd "$out/classes" && zip -q -r -X "$out/classes.jar" .)
"$BUILD_TOOLS/d8" --release --lib "$ANDROID_JAR" --min-api "$min_sdk" --output "$out/dex" "$out/classes.jar"

cp "$out/unsigned.apk" "$out/app.apk"
(cd "$out/dex" && zip -q -X "$out/app.apk" classes.dex)

# Bibliothèques natives : lib/<abi>/librmm_agent_android.so (extraites à l'installation,
# android:extractNativeLibs="true").
cp -R "$JNI_LIBS/." "$out/stage/lib/"
for so in "$out"/stage/lib/*/librmm_agent_android.so; do
  [ -f "$so" ] || { echo "aucune bibliothèque native dans $JNI_LIBS" >&2; exit 1; }
done
(cd "$out/stage" && zip -q -r -X "$out/app.apk" lib)

"$BUILD_TOOLS/zipalign" -f -p 4 "$out/app.apk" "$out/aligned.apk"
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-type PKCS12 --ks-pass "file:$KEYSTORE_PASS_FILE" \
  --out "$APK" "$out/aligned.apk"
"$BUILD_TOOLS/apksigner" verify --verbose "$APK"
echo "$APK"
