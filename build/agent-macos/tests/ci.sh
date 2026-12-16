#!/bin/sh
# Tests des scripts de signature de l'agent macOS (job agent-build-scripts de checks.yml) : sign.sh
# pose le hardened runtime et verify.sh refuse un binaire qui ne l'a pas (issue #52, ADR 0033), avec
# un rcodesign simulé (sortie de print-signature-info au format de rcodesign 0.29) et un .p12 jetable
# fabriqué par openssl. La signature réelle se prouve par la construction (agent-macos.yml).
#
#   sh build/agent-macos/tests/ci.sh
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
scripts="$root/build/agent-macos"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
ok() { echo "ok - $1"; }
ko() { echo "ÉCHEC - $1" >&2; failures=$((failures + 1)); }
check() { if eval "$2"; then ok "$1"; else ko "$1"; fi; }

# rcodesign simulé : `sign` note ses arguments, `verify` réussit, `print-signature-info` rend
# $FAKE_DIR/info.out.
mkdir -p "$work/bin"
cat > "$work/bin/rcodesign" <<'FAKE'
#!/bin/sh
case "$1" in
  sign) shift; printf '%s\n' "$@" > "$FAKE_DIR/sign.args" ;;
  verify) ;;
  print-signature-info) cat "$FAKE_DIR/info.out" ;;
  *) echo "rcodesign simulé : $1 inconnu" >&2; exit 2 ;;
esac
FAKE
chmod +x "$work/bin/rcodesign"
printf 'binaire' > "$work/rmm-agent"

# --- sign.sh : certificat jetable, drapeau runtime passé à rcodesign ----------------------------
openssl req -x509 -newkey rsa:2048 -nodes -subj "/CN=essai signature" -days 2 \
  -keyout "$work/key.pem" -out "$work/cert.pem" 2> /dev/null
mkdir -m 700 "$work/secrets"
printf 'mot-de-passe-essai' > "$work/secrets/macos_signing_password"
openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" \
  -passout "file:$work/secrets/macos_signing_password" -out "$work/signing.p12"
base64 < "$work/signing.p12" | tr -d '\n' > "$work/secrets/macos_signing_p12"
sha1=$(openssl x509 -in "$work/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')
printf 'Mach-O\n' > "$work/info.out"
sign() { # [empreinte attendue]
  FAKE_DIR="$work" PATH="$work/bin:$PATH" SIGNING_SECRETS_DIR="$work/secrets" \
    SIGNING_CERT_SHA1="${1:-$sha1}" sh "$scripts/sign.sh" "$work/rmm-agent" > "$work/sign.log" 2>&1
}
check "sign.sh : signature par le certificat attendu" 'sign'
check "sign.sh : hardened runtime demandé à rcodesign (--code-signature-flags runtime)" \
  'grep -A1 -x -- "--code-signature-flags" "$work/sign.args" | tail -n 1 | grep -qx runtime'
check "sign.sh : identifiant fixe et binaire en dernier argument" \
  'grep -A1 -x -- "--binary-identifier" "$work/sign.args" | tail -n 1 | grep -qx fr.aidalinfo.rmm-agent && [ "$(tail -n 1 "$work/sign.args")" = "$work/rmm-agent" ]'
rm -f "$work/sign.args"
check "sign.sh : autre certificat refusé, rien de signé" \
  '! sign 0000000000000000000000000000000000000000 && [ ! -e "$work/sign.args" ]'

# --- verify.sh : sortie de print-signature-info (binaire universel, deux tranches, deux
# répertoires de code chacune) --------------------------------------------------------------------
lower=$(printf '%s' "$sha1" | tr 'ABCDEF' 'abcdef')
info() { # <drapeaux de la 1re tranche> <drapeaux de la 2e tranche>
  for flags in "$1" "$2"; do
    cat <<INFO
- path: rmm-agent
  entity:
    mach_o:
      code_signature:
        code_directory:
          version: 0x20500
          flags: $flags
          identifier: fr.aidalinfo.rmm-agent
          digest_type: sha256
          executable_segment_flags: MAIN_BINARY
        alternative_code_directories:
        - - SHA1
          - version: 0x20500
            flags: $flags
            identifier: fr.aidalinfo.rmm-agent
        code_requirements:
        - designated(identifier "fr.aidalinfo.rmm-agent" and certificate leaf = H"$lower")
INFO
  done
}
verify() {
  FAKE_DIR="$work" PATH="$work/bin:$PATH" SIGNING_CERT_SHA1="$sha1" \
    sh "$scripts/verify.sh" "$work/rmm-agent" > "$work/verify.log" 2>&1
}
info 'CodeSignatureFlags(RUNTIME)' 'CodeSignatureFlags(RUNTIME)' > "$work/info.out"
check "verify.sh : certificat interne et hardened runtime acceptés" 'verify && grep -q "hardened runtime" "$work/verify.log"'
info 'CodeSignatureFlags(0x0)' 'CodeSignatureFlags(0x0)' > "$work/info.out"
check "verify.sh : signature sans hardened runtime refusée" \
  '! verify && grep -q "hardened runtime absent" "$work/verify.log"'
info 'CodeSignatureFlags(RUNTIME)' 'CodeSignatureFlags(0x0)' > "$work/info.out"
check "verify.sh : une tranche sans hardened runtime refusée" '! verify'
# Seul le répertoire de code alternatif (SHA-1) de la première tranche perd le drapeau.
info 'CodeSignatureFlags(RUNTIME)' 'CodeSignatureFlags(RUNTIME)' \
  | awk '/RUNTIME/ && ++n == 2 { sub(/RUNTIME/, "0x0") } { print }' > "$work/info.out"
check "verify.sh : un répertoire de code alternatif sans hardened runtime refusé" '! verify'
info 'CodeSignatureFlags(RUNTIME)' 'CodeSignatureFlags(RUNTIME)' | sed 's/^ *flags: .*$//' > "$work/info.out"
check "verify.sh : drapeaux illisibles refusés" '! verify'
info 'CodeSignatureFlags(RUNTIME)' 'CodeSignatureFlags(RUNTIME)' | sed "s/H\"$lower\"/H\"0000000000000000000000000000000000000000\"/" > "$work/info.out"
check "verify.sh : autre certificat refusé" '! verify'

[ "$failures" = 0 ] || { echo "$failures échec(s)" >&2; exit 1; }
echo "scripts de signature de l'agent macOS : tout est vert"
