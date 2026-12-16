#!/bin/sh
# Vérification de la signature du binaire universel par le certificat INTERNE (ADR 0017, issue #39),
# appelée par finalize.sh comme VERIFY_COMMAND (chemin du binaire en dernier argument) juste après
# sign.sh : `signed: true` n'est écrit dans le manifeste qu'après son succès.
#   1. `rcodesign verify` : signature de chaque tranche cohérente avec son contenu (code directory,
#      empreintes des pages, signature CMS) ;
#   2. l'exigence désignée de CHAQUE tranche (au moins deux) nomme l'identifiant attendu et le
#      certificat interne attendu par son empreinte SHA-1 (SIGNING_CERT_SHA1) ;
#   3. CHAQUE répertoire de code (principal et alternatifs, de chaque tranche) porte le drapeau
#      `runtime` (hardened runtime, issue #52, ADR 0033) : sans lui, une bibliothèque injectée
#      par DYLD_INSERT_LIBRARIES emprunterait les autorisations TCC de l'agent.
# Ne vérifie PAS la confiance de Gatekeeper (certificat interne, sans Developer ID : ADR 0017).
#
# Usage : SIGNING_CERT_SHA1=<empreinte> verify.sh <binaire>
set -eu

[ $# -ge 1 ] || { echo "usage : verify.sh <binaire>" >&2; exit 2; }
for binary do :; done
identifier=${SIGNING_IDENTIFIER:-fr.aidalinfo.rmm-agent}
expected=$(printf '%s' "${SIGNING_CERT_SHA1:-}" | tr -d ': ' | tr 'ABCDEF' 'abcdef')
[ -n "$expected" ] || { echo "verify.sh : SIGNING_CERT_SHA1 vide" >&2; exit 1; }

rcodesign verify "$binary" || { echo "verify.sh : signature invalide ($binary)" >&2; exit 1; }
info=$(rcodesign print-signature-info "$binary" 2>&1) \
  || { echo "verify.sh : signature illisible ($binary)" >&2; exit 1; }
# Exigence désignée de chaque tranche : identifiant ET certificat attendus, par son empreinte SHA-1
# (`identifier "…" and certificate root = H"<sha1>"`). Une simple recherche de l'empreinte dans tout le
# texte ne suffit pas : une suite de chiffres hexadécimaux peut s'y trouver par hasard.
designated=$(printf '%s\n' "$info" | grep 'designated(' | tr 'ABCDEF' 'abcdef' || true)
slices=$(printf '%s\n' "$info" | grep -c 'designated(' || true)
matching=$(printf '%s\n' "$designated" \
  | grep -F "identifier \"$identifier\"" | grep -ciF "= h\"$expected\"" || true)
[ "$slices" -ge 2 ] || { echo "verify.sh : exigence désignée absente d'une tranche ($slices)" >&2; exit 1; }
if [ "$matching" -ne "$slices" ]; then
  echo "verify.sh : signataire ou identifiant différent du certificat interne $expected ($matching/$slices tranches)" >&2
  exit 1
fi
# Drapeaux de chaque répertoire de code : `flags: CodeSignatureFlags(RUNTIME)` (rcodesign 0.29,
# bitflags 2). `executable_segment_flags:` n'est pas un drapeau de signature : écarté par le motif.
directories=$(printf '%s\n' "$info" | grep -Ec '^[[:space:]-]*flags:' || true)
hardened=$(printf '%s\n' "$info" | grep -E '^[[:space:]-]*flags:' | grep -c 'RUNTIME' || true)
if [ "$directories" -lt "$slices" ] || [ "$hardened" -ne "$directories" ]; then
  echo "verify.sh : hardened runtime absent ($hardened/$directories répertoires de code avec le drapeau runtime)" >&2
  exit 1
fi
echo "signature vérifiée : certificat interne $expected, identifiant $identifier, hardened runtime"
