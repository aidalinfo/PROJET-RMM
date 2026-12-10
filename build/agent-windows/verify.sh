#!/bin/sh
# Vérification de la signature Authenticode d'un rmm-agent.exe (ADR 0032, issues #39 et #141), appelée par
# finalize.sh comme VERIFY_COMMAND (chemin du binaire en dernier argument) juste après sign.sh :
# `signed: true` n'est écrit dans le manifeste qu'après son succès. Refuse, sauf si TOUT est vrai :
#   1. exactement UNE signature (pas de signature imbriquée ni ajoutée) ;
#   2. chaîne du signataire valide jusqu'à la racine de confiance (SIGNING_CA_FILE : par défaut la seule
#      racine Microsoft Identity Verification 2020, dont le SHA-256 est contrôlé) ;
#   3. signature horodatée (RFC 3161), horodatage valide jusqu'à cette même racine, CRL comprise ;
#   4. signataire dont le CN est exactement SIGNING_SUBJECT_CN (« PULSE MyIT ») : tout autre signataire
#      est refusé, même chaîné à la racine Microsoft.
#
# osslsigncode (2.16, épinglé par le Dockerfile) : on n'en croit pas le seul code de sortie (avant la 2.10,
# une vérification d'horodatage ratée sortait en 0 : mtrojnar/osslsigncode#509), on exige aussi les
# lignes de réussite de sa sortie. Libellés relevés sur une vraie sortie de la 2.16 (essai du 2026-12-10,
# docs/adr/0032) ; tests : build/agent-windows/tests/ci.sh. Pas de `-ignore-cdp` : bogué en 2.16 (il fait
# échouer la vérification de l'horodatage) ; la CRL de l'autorité d'horodatage se télécharge en HTTP.
#
# Usage : [SIGNING_CONF=…] [SIGNING_CA_FILE=…] [SIGNING_SUBJECT_CN=…] verify.sh <binaire>
set -eu

[ $# -ge 1 ] || { echo "usage : verify.sh <binaire>" >&2; exit 2; }
for binary do :; done
here=$(cd "$(dirname "$0")" && pwd)
conf=${SIGNING_CONF:-$here/signature-azure.conf}
[ -f "$conf" ] || { echo "verify.sh : $conf absent" >&2; exit 1; }
expected_cn_override=${SIGNING_SUBJECT_CN:-}
# shellcheck source=/dev/null
. "$conf"
[ -z "$expected_cn_override" ] || SIGNING_SUBJECT_CN=$expected_cn_override
root=$here/microsoft-identity-verification-root-2020.pem
ca_file=${SIGNING_CA_FILE:-$root}
fail() { echo "verify.sh : $binary : $*" >&2; exit 1; }

# La racine versionnée est bien celle qu'annonce signature-azure.conf (un fichier remplacé est refusé).
actual_root=$(openssl x509 -in "$root" -outform DER | sha256sum | cut -d' ' -f1 | tr 'abcdef' 'ABCDEF')
[ "$actual_root" = "$SIGNING_ROOT_SHA256" ] || fail "racine $root inattendue (SHA-256 $actual_root)"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM
status=0
osslsigncode verify -in "$binary" -CAfile "$ca_file" -TSA-CAfile "$root" > "$work/verify.log" 2>&1 || status=$?
if [ "$status" -ne 0 ]; then
  cat "$work/verify.log" >&2
  fail "osslsigncode verify a échoué ($status)"
fi
count() { grep -c -- "$1" "$work/verify.log" || true; }
[ "$(count '^Signature Index: ')" = 1 ] || { cat "$work/verify.log" >&2; fail "une seule signature attendue"; }
[ "$(count '^Number of verified signatures: 1$')" = 1 ] || { cat "$work/verify.log" >&2; fail "signature non vérifiée"; }
[ "$(count '^Signature verification: ok$')" = 1 ] || { cat "$work/verify.log" >&2; fail "chaîne du signataire refusée"; }
[ "$(count '^Timestamp Server Signature verification: ok$')" = 1 ] \
  || { cat "$work/verify.log" >&2; fail "horodatage absent ou refusé"; }
[ "$(count 'Timestamp is not available')" = 0 ] || fail "signature non horodatée"
[ "$(count '^Timestamp Server Signature verification: failed')" = 0 ] || fail "horodatage refusé"
[ "$(grep -v '^[[:space:]]*$' "$work/verify.log" | tail -n 1)" = Succeeded ] \
  || { cat "$work/verify.log" >&2; fail "osslsigncode ne conclut pas « Succeeded »"; }

# Sujet du signataire : première ligne « Subject: » du bloc « Signer's certificate: » (les blocs suivants
# décrivent l'autorité d'horodatage et la chaîne). Format RFC 2253 : « CN=…,O=…,L=…,C=FR ».
subject=$(awk '/^Signer.s certificate:/ { block = 1; next }
               block && /^[[:space:]]+Subject: / { sub(/^[[:space:]]+Subject: /, ""); print; exit }
               block && /^[^[:space:]]/ { exit }' "$work/verify.log")
[ -n "$subject" ] || fail "sujet du signataire introuvable"
# Éléments du nom séparés par des virgules non échappées : exactement un CN, égal à l'attendu.
cns=$(printf '%s\n' "$subject" | sed 's/\\,/\x01/g' | tr ',' '\n' | grep '^CN=' || true)
[ "$(printf '%s\n' "$cns" | grep -c '^CN=' || true)" = 1 ] || fail "signataire « $subject » : un seul CN attendu"
[ "$cns" = "CN=$SIGNING_SUBJECT_CN" ] || fail "signataire « $subject » refusé : seul CN=$SIGNING_SUBJECT_CN est accepté"

timestamp=$(sed -n 's/^[[:space:]]*Timestamp time: //p' "$work/verify.log" | head -n 1)
echo "signature vérifiée : $subject, horodatée le $timestamp, chaîne et horodatage jusqu'à la racine Microsoft Identity Verification 2020"
