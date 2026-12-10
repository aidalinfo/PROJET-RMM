#!/bin/sh
# Essai de la chaîne de signature Windows à CHAQUE construction (Dockerfile), avec ou sans les secrets
# d'Azure (ADR 0032) : sur une COPIE d'un vrai rmm-agent.exe, avec une autorité et un certificat
# JETABLES générés ici (jamais conservés : dossier temporaire effacé dans la même étape), jsign signe et
# horodate par le vrai serveur d'horodatage (signature-azure.conf), puis verify.sh doit :
#   - accepter cette signature quand on lui donne l'autorité jetable comme racine ;
#   - la refuser avec la racine Microsoft (un certificat « CN=PULSE MyIT » qui ne vient pas d'Azure) ;
#   - la refuser si un autre CN est attendu ;
#   - refuser le binaire non signé, et le binaire signé SANS horodatage.
# Seule la partie Azure (jeton, profil) ne s'essaie qu'avec les secrets (runs de livraison).
#
# Usage : [JSIGN_JAR=/opt/jsign/jsign.jar] essai-signature.sh <rmm-agent.exe>
set -eu

[ $# -eq 1 ] || { echo "usage : essai-signature.sh <rmm-agent.exe>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
jar=${JSIGN_JAR:-/opt/jsign/jsign.jar}
# shellcheck source=/dev/null
. "$here/signature-azure.conf"

umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM
fail() { echo "essai de signature : $*" >&2; exit 1; }

openssl req -x509 -newkey rsa:3072 -nodes -days 2 -subj "/CN=rmm essai jetable CA" \
  -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign,cRLSign \
  -keyout "$work/ca.key" -out "$work/ca.pem" 2> /dev/null
openssl req -newkey rsa:3072 -nodes -subj "/C=FR/L=Clisson/O=$SIGNING_SUBJECT_CN/CN=$SIGNING_SUBJECT_CN" \
  -keyout "$work/leaf.key" -out "$work/leaf.csr" 2> /dev/null
printf 'basicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=codeSigning\n' > "$work/ext"
openssl x509 -req -days 2 -in "$work/leaf.csr" -CA "$work/ca.pem" -CAkey "$work/ca.key" -CAcreateserial \
  -extfile "$work/ext" -out "$work/leaf.pem" 2> /dev/null
printf '%s\n' "essai-jetable" > "$work/pass"
openssl pkcs12 -export -inkey "$work/leaf.key" -in "$work/leaf.pem" -certfile "$work/ca.pem" -name essai \
  -passout "file:$work/pass" -out "$work/essai.p12"

jsign() { java -jar "$jar" --storetype PKCS12 --keystore "$work/essai.p12" --storepass "file:$work/pass" \
  --alias essai --alg SHA-256 --replace "$@" > "$work/jsign.log" 2>&1 || { cat "$work/jsign.log" >&2; fail "jsign a échoué"; }; }

cp "$1" "$work/horodate.exe"
jsign --tsaurl "$SIGNING_TSA_URL" --tsmode RFC3161 --tsretries 3 --tsretrywait 10 "$work/horodate.exe"
cp "$1" "$work/sans-horodatage.exe"
jsign "$work/sans-horodatage.exe"
! cmp -s "$1" "$work/horodate.exe" || fail "binaire inchangé par jsign"

verify() { sh "$here/verify.sh" "$@" > "$work/verify.out" 2>&1; }
SIGNING_CA_FILE="$work/ca.pem" verify "$work/horodate.exe" \
  || { cat "$work/verify.out" >&2; fail "signature jetable horodatée refusée"; }
cat "$work/verify.out"
verify "$work/horodate.exe" && fail "un certificat CN=$SIGNING_SUBJECT_CN hors d'Azure a été accepté (racine Microsoft)"
SIGNING_CA_FILE="$work/ca.pem" SIGNING_SUBJECT_CN="Autre editeur" verify "$work/horodate.exe" \
  && fail "un autre signataire que CN=Autre editeur a été accepté"
SIGNING_CA_FILE="$work/ca.pem" verify "$1" && fail "un binaire non signé a été accepté"
SIGNING_CA_FILE="$work/ca.pem" verify "$work/sans-horodatage.exe" && fail "une signature sans horodatage a été acceptée"
echo "essai de signature (autorité jetable, horodatage $SIGNING_TSA_URL) : OK"
