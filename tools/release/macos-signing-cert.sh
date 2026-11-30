#!/bin/sh
# Certificat de signature de code INTERNE de l'agent macOS (ADR 0017) : clé RSA 3072 et certificat
# auto-signé de 10 ans, contraint à la signature de code (extendedKeyUsage = codeSigning), emballés
# dans un .p12 que la chaîne de construction (build/agent-macos/sign.sh, rcodesign) utilise pour
# signer le binaire universel. Le MÊME certificat doit servir pour toutes les versions : macOS (TCC)
# attache les autorisations « Enregistrement de l'écran » et « Accessibilité » à l'exigence désignée
# du binaire (identifiant + empreinte du certificat), qui ne change donc pas d'une version à l'autre.
# Le renouveler fait perdre ces autorisations sur tous les Mac.
#
# À lancer par un humain, une fois, sur un poste de confiance (pas dans la CI). Aucun secret en
# argument (S11) : le mot de passe du .p12 est lu dans un fichier (--password-file) ou sur la
# première ligne de l'entrée standard. Tous les fichiers produits sont créés en 0600 (umask 077).
#
#   tools/release/macos-signing-cert.sh --out <dossier neuf> [--password-file <fichier>] < mot-de-passe
#
# Produit dans <dossier> : rmm-agent-macos-signing.p12 (clé + certificat, chiffré),
# rmm-agent-macos-signing.crt (certificat public, PEM) ; la clé en clair n'est jamais gardée.
# Puis affiche les trois commandes `seve secrets set` à lancer (valeurs sur l'entrée standard).
#
# OpenSSL 3 (Linux, ou Homebrew sur un Mac) : le .p12 est chiffré en PBE-SHA1-3DES / MAC SHA-1,
# format que rcodesign et le trousseau de macOS savent lire.
set -eu

usage() {
  echo "usage : $0 --out <dossier neuf> [--password-file <fichier>]  (sinon : mot de passe sur l'entrée standard)" >&2
  exit 2
}

out=""
password_file=""
while [ $# -gt 0 ]; do
  case "$1" in
    --out) [ $# -ge 2 ] || usage; out=$2; shift 2 ;;
    --password-file) [ $# -ge 2 ] || usage; password_file=$2; shift 2 ;;
    --password|--pass|-p)
      echo "le mot de passe ne se passe jamais en argument (visible par ps) : --password-file ou entrée standard" >&2
      exit 2 ;;
    *) usage ;;
  esac
done
[ -n "$out" ] || usage
[ ! -e "$out" ] || { echo "$out existe déjà : choisir un dossier neuf (rien n'est écrasé)" >&2; exit 1; }
command -v openssl >/dev/null 2>&1 || { echo "openssl introuvable" >&2; exit 1; }

umask 077
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM

# Mot de passe : première ligne du fichier ou de l'entrée standard, sans fin de ligne.
password=""
if [ -n "$password_file" ]; then
  IFS= read -r password < "$password_file" || [ -n "$password" ] \
    || { echo "mot de passe absent de $password_file" >&2; exit 1; }
else
  IFS= read -r password || [ -n "$password" ] \
    || { echo "mot de passe absent de l'entrée standard" >&2; exit 1; }
fi
[ "${#password}" -ge 12 ] || { echo "mot de passe trop court (12 caractères au moins)" >&2; exit 1; }
printf '%s' "$password" > "$work/pass"
unset password

name="rmm-agent-macos-signing"
openssl req -x509 -newkey rsa:3072 -sha256 -days 3650 -nodes \
  -keyout "$work/key.pem" -out "$out/$name.crt" \
  -subj "/CN=PROJET-RMM agent macOS (signature interne)/O=Aidalinfo" \
  -addext "basicConstraints=critical,CA:FALSE" \
  -addext "keyUsage=critical,digitalSignature" \
  -addext "extendedKeyUsage=critical,codeSigning" \
  -addext "subjectKeyIdentifier=hash" 2>/dev/null
openssl pkcs12 -export -inkey "$work/key.pem" -in "$out/$name.crt" \
  -name "PROJET-RMM agent macOS" -out "$out/$name.p12" \
  -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1 \
  -passout "file:$work/pass"
# Contrôle : le .p12 s'ouvre avec ce mot de passe et contient le certificat.
openssl pkcs12 -in "$out/$name.p12" -passin "file:$work/pass" -nokeys -clcerts 2>/dev/null \
  | openssl x509 -noout -ext extendedKeyUsage 2>/dev/null | grep -q "Code Signing" \
  || { echo "contrôle du .p12 en échec" >&2; exit 1; }
chmod 0600 "$out/$name.p12"
chmod 0644 "$out/$name.crt"

fingerprint=$(openssl x509 -in "$out/$name.crt" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')
echo "certificat : $out/$name.crt (SHA-1 $fingerprint, valable 10 ans)"
echo "clé et certificat chiffrés : $out/$name.p12 (0600)"
echo
echo "Déposer les trois secrets de livraison (valeurs sur l'entrée standard, jamais en argument) :"
printf '  base64 < "%s" | tr -d %s | seve secrets set projet-rmm RMM_MACOS_SIGNING_P12 --usage livraison\n' "$out/$name.p12" "'\\n'"
echo "  seve secrets set projet-rmm RMM_MACOS_SIGNING_P12_PASSWORD --usage livraison   # saisie sans écho"
echo "  echo $fingerprint | seve secrets set projet-rmm RMM_MACOS_SIGNING_CERT_SHA1 --usage livraison   # public"
echo
echo "Conserver le .p12 et son mot de passe hors ligne (coffre) : le perdre oblige à changer de"
echo "certificat, donc à redonner les autorisations TCC sur tous les Mac."
