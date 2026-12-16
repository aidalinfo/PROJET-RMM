#!/bin/sh
# Signature du binaire universel de l'agent macOS par le certificat INTERNE (ADR 0017), appelée par
# finalize.sh comme SIGN_COMMAND (chemin du binaire en dernier argument), dans l'image de
# construction, quand les secrets BuildKit sont présents et non vides :
#   <secrets>/macos_signing_p12       le .p12 en base64 (une ligne)
#   <secrets>/macos_signing_password  son mot de passe (une ligne)
# et SIGNING_CERT_SHA1 = empreinte SHA-1 attendue du certificat (publique, passée en argument de
# construction : elle entre dans le cache de BuildKit, qui ignore le contenu des secrets ; une
# construction signée ne réutilise donc jamais une étape construite sans signature). Un .p12 dont le
# certificat n'a pas cette empreinte est refusé : jamais de signature par un autre certificat, qui
# ferait perdre les autorisations TCC sur tous les Mac.
#
# Le .p12 décodé et le mot de passe ne vivent que dans un dossier temporaire 0700, effacé en sortie ;
# rien n'est passé en argument (S11).
#
# rcodesign (apple-codesign, épinglé par le Dockerfile) signe les deux tranches du binaire universel :
# identifiant fixe fr.aidalinfo.rmm-agent, sans horodatage (inutile sans notarisation ; le serveur
# d'Apple est en HTTP, fermé sur les runners), AVEC le « hardened runtime » (drapeau `runtime`,
# issue #52, ADR 0033) : le binaire porte les autorisations TCC, le système doit donc refuser d'y
# charger du code étranger (variables DYLD_*, bibliothèques non signées par Apple ou par nous). Il
# ne charge que des frameworks de /System/Library/Frameworks, admis par la validation des
# bibliothèques. verify.sh refuse un binaire dont une tranche n'a pas ce drapeau. Le drapeau
# n'entre pas dans l'exigence désignée implicite, qui reste
#   identifier "fr.aidalinfo.rmm-agent" and certificate leaf = H"<SHA-1 du certificat>"
# stable d'une version à l'autre : TCC garde les autorisations après une mise à jour.
#
# Usage : SIGNING_CERT_SHA1=<empreinte> [SIGNING_SECRETS_DIR=/run/secrets] sign.sh <binaire>
set -eu

[ $# -ge 1 ] || { echo "usage : sign.sh <binaire>" >&2; exit 2; }
for binary do :; done
secrets=${SIGNING_SECRETS_DIR:-/run/secrets}
identifier=${SIGNING_IDENTIFIER:-fr.aidalinfo.rmm-agent}
expected=$(printf '%s' "${SIGNING_CERT_SHA1:-}" | tr -d ': ' | tr 'abcdef' 'ABCDEF')

[ -s "$secrets/macos_signing_p12" ] || { echo "sign.sh : secret macos_signing_p12 absent" >&2; exit 1; }
[ -s "$secrets/macos_signing_password" ] || { echo "sign.sh : secret macos_signing_password absent" >&2; exit 1; }
[ -n "$expected" ] || {
  echo "sign.sh : SIGNING_CERT_SHA1 vide : empreinte du certificat interne attendue (build/agent-macos/signing-cert.sha1)" >&2
  exit 1
}

umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM
base64 -d < "$secrets/macos_signing_p12" > "$work/signing.p12" \
  || { echo "sign.sh : macos_signing_p12 n'est pas du base64" >&2; exit 1; }
# Mot de passe sans fin de ligne.
tr -d '\r\n' < "$secrets/macos_signing_password" > "$work/password"

openssl pkcs12 -in "$work/signing.p12" -passin "file:$work/password" -nokeys -clcerts \
  > "$work/cert.pem" 2> "$work/openssl.err" \
  || { echo "sign.sh : .p12 illisible (mot de passe ?) : $(cat "$work/openssl.err")" >&2; exit 1; }
actual=$(openssl x509 -in "$work/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')
if [ "$actual" != "$expected" ]; then
  echo "sign.sh : certificat du .p12 ($actual) différent du certificat interne attendu ($expected) : refusé" >&2
  exit 1
fi

rcodesign sign \
  --p12-file "$work/signing.p12" \
  --p12-password-file "$work/password" \
  --binary-identifier "$identifier" \
  --code-signature-flags runtime \
  --timestamp-url none \
  "$binary"
echo "signé par le certificat interne $actual"
# Trace de la signature posée (identifiant, empreintes, certificat) dans le journal de construction.
rcodesign print-signature-info "$binary"
