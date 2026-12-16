#!/bin/sh
# Play App Signing, « utiliser ma clé existante » (ADR 0020, 03/12/2026) : chiffre la clé de production
# Android pour Google avec PEPK (outil de Google), dans l'image build/agent-android/pepk.Dockerfile.
# La sortie est chiffrée par la clé publique de Google : seul Google peut la lire.
#
#   - magasin et mot de passe : secrets BuildKit android_signing_keystore (PKCS12 en base64) et
#     android_signing_password, les mêmes que pour l'APK ;
#   - clé publique de chiffrement : build/agent-android/play-encryption-public-key.pem, téléchargée
#     dans la Play Console (écran « Exporter et importer une clé depuis un keystore Java ») ;
#   - contrôle : le certificat joint est celui de la clé attendue (SIGNING_CERT_SHA256), et la clé publique
#     de Google est celle dont l'empreinte SHA-256 est épinglée (play-encryption-public-key.sha256, issue #50) :
#     une clé publique étrangère, présente, est refusée avant toute lecture de la clé de production.
#
# Sans secrets ou sans clé de Google : ESSAI (clé jetable, clé de chiffrement jetable), sortie nommée
# « ESSAI-NON-TELEVERSABLE » ; REQUIRE_RELEASE=1 refuse alors de continuer.
#
# PEPK ne lit les mots de passe qu'en argument (--keystore-pass) ou au clavier (console). Pas en argument
# (S11) : le mot de passe lui est tapé dans un pseudo-terminal (script(1)), depuis un fichier.
#
# Usage : PEPK_JAR=… SIGNING_CERT_SHA256=… pepk.sh <sortie>
set -eu

out=$1
secrets=${SIGNING_SECRETS_DIR:-/run/secrets}
google_key=${PLAY_ENCRYPTION_KEY:-build/agent-android/play-encryption-public-key.pem}
# Empreinte SHA-256 épinglée de la clé publique de Google (lignes non commentées du fichier versionné).
google_pin=build/agent-android/play-encryption-public-key.sha256
expected=$(printf '%s' "${SIGNING_CERT_SHA256:-}" | tr -d ': \n' | tr 'A-F' 'a-f')
: "${PEPK_JAR:?}"

fail() { echo "$*" >&2; exit 1; }

# Clé publique de Google présente : son empreinte doit être celle épinglée, avant tout le reste.
if [ -e "$google_key" ]; then
  pinned=$(grep -v '^#' "$google_pin" 2>/dev/null | tr -d '[:space:]' | tr 'A-F' 'a-f') || pinned=""
  [ -n "$pinned" ] || fail "aucune empreinte épinglée pour la clé publique de Google ($google_pin) : refus"
  google_sha=$(sha256sum "$google_key" | cut -d' ' -f1)
  [ "$google_sha" = "$pinned" ] \
    || fail "clé publique de Google d'empreinte inattendue ($google_sha, attendu $pinned) : refus"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
release=true

if [ -s "$secrets/android_signing_keystore" ] && [ -s "$secrets/android_signing_password" ]; then
  base64 -d < "$secrets/android_signing_keystore" > "$work/release.p12" \
    || fail "magasin de signature illisible (PKCS12 en base64 attendu)"
  keystore=$work/release.p12
  pass_file=$secrets/android_signing_password
else
  release=false
  echo "secrets de signature absents : ESSAI avec une clé jetable"
  head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > "$work/pass"
  keytool -genkeypair -keystore "$work/essai.p12" -storetype PKCS12 -storepass:file "$work/pass" \
    -alias essai -keyalg RSA -keysize 3072 -validity 3650 -dname "CN=essai PEPK" > "$work/keytool.log" 2>&1 \
    || { cat "$work/keytool.log" >&2; fail "clé d'essai non générée"; }
  keystore=$work/essai.p12
  pass_file=$work/pass
fi

if grep -q 'BEGIN PUBLIC KEY' "$google_key" 2>/dev/null; then
  encryption_key=$google_key
else
  release=false
  echo "clé publique de Google absente ($google_key) : ESSAI avec une clé de chiffrement jetable"
  openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:4096 -out "$work/google-essai.key" 2> /dev/null
  openssl pkey -in "$work/google-essai.key" -pubout -out "$work/google-essai.pem"
  encryption_key=$work/google-essai.pem
fi
if [ "$release" != true ] && [ "${REQUIRE_RELEASE:-0}" = 1 ]; then
  fail "clé de production ou clé publique de Google manquante : refus (REQUIRE_RELEASE=1)"
fi

# Alias de l'unique clé du magasin.
keytool -list -keystore "$keystore" -storetype PKCS12 -storepass:file "$pass_file" > "$work/keys.txt" 2>&1 \
  || { cat "$work/keys.txt" >&2; fail "magasin de signature illisible"; }
[ "$(grep -c 'PrivateKeyEntry' "$work/keys.txt")" -eq 1 ] || fail "le magasin doit contenir une seule clé"
alias=$(sed -n '/PrivateKeyEntry/s/, .*//p' "$work/keys.txt")
[ -n "$alias" ] || fail "alias de la clé introuvable"

# Empreinte du certificat du magasin : celle de la clé de production attendue.
keytool -exportcert -rfc -keystore "$keystore" -storetype PKCS12 -storepass:file "$pass_file" \
  -alias "$alias" -file "$work/cert.pem" > /dev/null 2>&1 || fail "certificat illisible"
signer=$(keytool -printcert -file "$work/cert.pem" | sed -n 's/^[[:space:]]*SHA256: //p' | head -n 1 \
  | tr -d ': ' | tr 'A-F' 'a-f')
if [ "$release" = true ]; then
  [ -n "$expected" ] || fail "aucune empreinte attendue (build/agent-android/signing-cert.sha256)"
  [ "$signer" = "$expected" ] || fail "clé différente de celle attendue ($signer, attendu $expected) : refus"
fi

name=pulse-rmm-pepk.zip
[ "$release" = true ] || name=pulse-rmm-pepk-ESSAI-NON-TELEVERSABLE.zip
mkdir -p "$out"
# Mot de passe du magasin puis de la clé (identiques en PKCS12), tapés dans le pseudo-terminal.
{ cat "$pass_file"; echo; cat "$pass_file"; echo; } > "$work/typed"
script -q -e -c "java -jar '$PEPK_JAR' --keystore='$keystore' --alias='$alias' --output='$out/$name' \
  --include-cert --rsa-aes-encryption --encryption-key-path='$encryption_key'" /dev/null \
  < "$work/typed" > "$work/pepk.log" 2>&1 \
  || { grep -v -F -f "$work/typed" "$work/pepk.log" >&2; fail "PEPK a échoué"; }
rm -f "$work/typed"
[ -s "$out/$name" ] || fail "PEPK n'a rien produit"

size=$(wc -c < "$out/$name" | tr -d ' ')
sha=$(sha256sum "$out/$name" | cut -d' ' -f1)
cat > "$out/pepk.json" <<JSON
{
  "file": "$name",
  "size": $size,
  "sha256": "$sha",
  "release": $release,
  "alias": "$alias",
  "signer_sha256": "$signer"
}
JSON
cat "$out/pepk.json"
