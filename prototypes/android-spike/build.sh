#!/usr/bin/env bash
# Construit l'APK du prototype sans Gradle : aapt2, javac, d8, zipalign, apksigner (build-tools du SDK).
# Signé par la clé de débogage locale (~/.android/debug.keystore) : prototype, jamais distribué.
set -euo pipefail

SDK=${ANDROID_SDK_ROOT:-/opt/homebrew/share/android-commandlinetools}
BT=$SDK/build-tools/${BUILD_TOOLS:-34.0.0}
JAR=$SDK/platforms/${PLATFORM:-android-34}/android.jar
export JAVA_HOME=${JAVA_HOME:-/opt/homebrew/opt/openjdk@17}
export PATH="$JAVA_HOME/bin:$PATH"
# Mot de passe public de la clé de débogage Android, lu par apksigner dans l'environnement (S11).
export KS_PASS=${KS_PASS:-android}

HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${OUT:-$HERE/build}
rm -rf "$OUT"
mkdir -p "$OUT/gen" "$OUT/classes" "$OUT/dex"

"$BT/aapt2" compile --dir "$HERE/res" -o "$OUT/res.zip"
"$BT/aapt2" link -I "$JAR" --manifest "$HERE/AndroidManifest.xml" -A "$HERE/assets" \
  --java "$OUT/gen" --min-sdk-version 29 --target-sdk-version 34 \
  --version-code 1 --version-name 0.0.1-spike -o "$OUT/unsigned.apk" "$OUT/res.zip"
javac -source 8 -target 8 -bootclasspath "$JAR:$BT/core-lambda-stubs.jar" -Xlint:-options -encoding UTF-8 \
  -d "$OUT/classes" $(find "$HERE/src" "$OUT/gen" -name '*.java')
"$BT/d8" --lib "$JAR" --min-api 29 --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')
(cd "$OUT/dex" && zip -q "$OUT/unsigned.apk" classes.dex)
"$BT/zipalign" -f 4 "$OUT/unsigned.apk" "$OUT/aligned.apk"
"$BT/apksigner" sign --ks "${KEYSTORE:-$HOME/.android/debug.keystore}" --ks-pass env:KS_PASS \
  --out "$OUT/rmm-spike.apk" "$OUT/aligned.apk"
echo "$OUT/rmm-spike.apk"
