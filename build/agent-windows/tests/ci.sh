#!/bin/sh
# Tests des scripts de construction de l'agent Windows (job agent-build-scripts de checks.yml) :
# version de recette (recette-version.sh), contrôle des binaires extraits (check-dist.sh), ressource
# VERSIONINFO (check-versioninfo.sh, issue #154), liste blanche
# des DLL importées (check-imports.sh, issue #44), étape de
# signature des finalize.sh Windows, Linux et macOS (issue #39) et signature Azure de l'agent Windows
# (sign.sh, verify.sh, ADR 0032 : jsign et osslsigncode simulés), sur des
# copies temporaires du Cargo.toml et du Cargo.lock du dépôt et de faux binaires.
#
#   sh build/agent-windows/tests/ci.sh
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
scripts="$root/build/agent-windows"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0
ok() { echo "ok - $1"; }
ko() { echo "ÉCHEC - $1" >&2; failures=$((failures + 1)); }
check() { if eval "$2"; then ok "$1"; else ko "$1"; fi; }

ws_version() { sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$1" | head -n 1; }
current=$(ws_version "$root/Cargo.toml")
major=${current%%.*}; rest=${current#*.}; minor=${rest%%.*}; patch=${rest#*.}
expected="$major.$minor.$((patch + 1))-recette.20261128104500"

# --- recette-version.sh -------------------------------------------------------------------------
mkdir "$work/ws"
cp "$root/Cargo.toml" "$root/Cargo.lock" "$work/ws/"
version=$(RECETTE_STAMP=20261128104500 sh "$scripts/recette-version.sh" "$work/ws")
check "version de recette = patch + 1 et suffixe horodaté" '[ "$version" = "$expected" ]'
check "Cargo.toml réécrit" '[ "$(ws_version "$work/ws/Cargo.toml")" = "$expected" ]'
members=$(grep -c '^name = "rmm-' "$root/Cargo.lock")
rewritten=$(grep -c "^version = \"$expected\"" "$work/ws/Cargo.lock")
check "chaque paquet du workspace réécrit dans Cargo.lock ($members)" '[ "$rewritten" = "$members" ] && [ "$members" -gt 0 ]'
changed=$(diff "$root/Cargo.lock" "$work/ws/Cargo.lock" | grep -c '^>' || true)
check "aucun paquet du registre touché" '[ "$changed" = "$members" ]'
changed=$(diff "$root/Cargo.toml" "$work/ws/Cargo.toml" | grep -c '^>' || true)
check "une seule ligne changée dans Cargo.toml" '[ "$changed" = 1 ]'
check "le dépôt n'est pas touché" '[ "$(ws_version "$root/Cargo.toml")" = "$current" ]'
check "une version de recette ne se réécrit pas une seconde fois" \
  '! RECETTE_STAMP=1 sh "$scripts/recette-version.sh" "$work/ws" 2> /dev/null'
check "horodatage invalide refusé" \
  '! RECETTE_STAMP=abc sh "$scripts/recette-version.sh" "$work/ws" 2> /dev/null'
mkdir "$work/vide"
printf '[workspace.package]\nversion = "1.2.3"\n' > "$work/vide/Cargo.toml"
printf '[[package]]\nname = "serde"\nversion = "1.2.3"\nsource = "registry+x"\n' > "$work/vide/Cargo.lock"
check "Cargo.lock sans paquet du workspace refusé" \
  '! sh "$scripts/recette-version.sh" "$work/vide" 2> /dev/null'
check "la version de recette passe le contrôle de l agent (caractères, 64 au plus)" \
  'printf "%s" "$version" | grep -Eq "^[0-9A-Za-z][0-9A-Za-z.+_-]{0,63}$"'

# --- check-dist.sh et check-versioninfo.sh (issue #154) ----------------------------------------
# Chaîne en UTF-16LE (octet nul après chaque caractère ASCII), comme dans la ressource VERSIONINFO.
utf16() { printf "$(printf '%s' "$1" | sed 's/./&\\000/g')"; }
# VERSIONINFO simulée : clés et valeurs séparées par le terminateur et le bourrage (octets nuls).
fake_versioninfo() { # <version> [éditeur]
  utf16 VS_VERSION_INFO; printf '\000\000\275\004\357\376'; utf16 StringFileInfo; printf '\000\000'
  for pair in "CompanyName=${2:-PULSE MyIT}" "FileDescription=Pulse RMM Agent" "FileVersion=$1" \
    "OriginalFilename=rmm-agent.exe" "ProductName=Pulse RMM" "ProductVersion=$1"; do
    printf '\000\000\064\000'; utf16 "${pair%%=*}"; printf '\000\000'; utf16 "${pair#*=}"; printf '\000\000'
  done
}
fake_dist() { # <dossier> <version> <marqueur : 0|1> [VERSIONINFO : 1|0, défaut 1]
  for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
    mkdir -p "$1/$target"
    {
      if [ "$3" = 1 ]; then printf 'MZ...RMM_RECETTE_SCM...'; else printf 'MZ...agent livré...'; fi
      if [ "${4:-1}" = 1 ]; then fake_versioninfo "$2"; fi
      # Certificat Authenticode : contient PULSE MyIT, ne vaut jamais une VERSIONINFO.
      printf 'CN=PULSE MyIT'
    } > "$1/$target/rmm-agent.exe"
  done
  cat > "$1/manifest.json" <<JSON
{
  "product": "rmm-agent",
  "version": "$2",
  "files": [
    {"name": "rmm-agent.exe", "path": "x86_64-pc-windows-msvc/rmm-agent.exe"},
    {"name": "rmm-agent.exe", "path": "aarch64-pc-windows-msvc/rmm-agent.exe"}
  ]
}
JSON
}
fake_dist "$work/livre" "$current" 0
fake_dist "$work/recette" "$expected" 1
fake_dist "$work/livre-pollue" "$current" 1
fake_dist "$work/recette-vide" "$expected" 0
check "construction livrée acceptée" 'sh "$scripts/check-dist.sh" livre "$work/livre" "$root/Cargo.toml" > /dev/null'
check "construction livrée contenant le code de recette refusée" \
  '! sh "$scripts/check-dist.sh" livre "$work/livre-pollue" "$root/Cargo.toml" 2> /dev/null'
check "construction livrée d une autre version refusée" \
  '! sh "$scripts/check-dist.sh" livre "$work/recette" "$root/Cargo.toml" 2> /dev/null'
check "binaire de recette accepté" 'sh "$scripts/check-dist.sh" recette "$work/recette" "$expected" > /dev/null'
check "binaire de recette sans le code de recette refusé" \
  '! sh "$scripts/check-dist.sh" recette "$work/recette-vide" "$expected" 2> /dev/null'
check "binaire de recette à la version livrée refusé" \
  '! sh "$scripts/check-dist.sh" recette "$work/livre-pollue" "$current" 2> /dev/null'
fake_dist "$work/livre-sans-vi" "$current" 0 0
check "construction livrée sans VERSIONINFO refusée (le CN du certificat ne suffit pas)" \
  '! sh "$scripts/check-dist.sh" livre "$work/livre-sans-vi" "$root/Cargo.toml" 2> /dev/null'
fake_dist "$work/livre-vi-ancienne" "$current" 0
fake_versioninfo 0.0.1 > "$work/livre-vi-ancienne/x86_64-pc-windows-msvc/rmm-agent.exe"
check "construction livrée dont la VERSIONINFO porte une autre version refusée" \
  '! sh "$scripts/check-dist.sh" livre "$work/livre-vi-ancienne" "$root/Cargo.toml" 2> /dev/null'
check "check-versioninfo : ressource à la version attendue acceptée" \
  'sh "$scripts/check-versioninfo.sh" "$work/livre/x86_64-pc-windows-msvc/rmm-agent.exe" "$current" > /dev/null'
fake_versioninfo "$current" "Autre Editeur" > "$work/vi-editeur.exe"
check "check-versioninfo : autre éditeur refusé" \
  '! sh "$scripts/check-versioninfo.sh" "$work/vi-editeur.exe" "$current" 2> /dev/null'
printf 'MZ...FileVersion%s...CompanyNamePULSE MyIT' "$current" > "$work/vi-ascii.exe"
check "check-versioninfo : chaînes ASCII éparses sans ressource refusées" \
  '! sh "$scripts/check-versioninfo.sh" "$work/vi-ascii.exe" "$current" 2> /dev/null'
vi_line=$(grep -nF 'check-versioninfo.sh "${exe}" "${version}"' "$scripts/Dockerfile" | head -n 1 | cut -d: -f1)
finalize_line=$(grep -nF 'finalize.sh /out' "$scripts/Dockerfile" | head -n 1 | cut -d: -f1)
check "le Dockerfile contrôle la VERSIONINFO avant la signature (finalize.sh)" \
  '[ -n "$vi_line" ] && [ -n "$finalize_line" ] && [ "$vi_line" -lt "$finalize_line" ]'
rm "$work/recette/aarch64-pc-windows-msvc/rmm-agent.exe"
check "cible manquante refusée" '! sh "$scripts/check-dist.sh" recette "$work/recette" "$expected" > /dev/null 2>&1'

# --- check-imports.sh (issue #44) -------------------------------------------------------------
# Imports réels de rmm-agent.exe v0.10.0 (x86_64, journal du run agent-windows du tag) : sas.dll et
# mfplat.dll, absentes de Windows Server Core, empêchaient l'agent de démarrer.
cat > "$work/imports-v0.10.0" <<'IMPORTS'
KERNEL32.dll
advapi32.dll
api-ms-win-core-synch-l1-2-0.dll
bcrypt.dll
bcryptprimitives.dll
combase.dll
crypt32.dll
d3d11.dll
dwmapi.dll
dxgi.dll
gdi32.dll
iphlpapi.dll
mfplat.dll
netapi32.dll
ntdll.dll
ole32.dll
oleaut32.dll
sas.dll
shell32.dll
user32.dll
userenv.dll
wevtapi.dll
ws2_32.dll
wtsapi32.dll
IMPORTS
check "imports de la v0.10.0 (sas.dll, mfplat.dll) refusés" \
  '! sh "$scripts/check-imports.sh" "$work/imports-v0.10.0" 2> "$work/imports.err" && grep -q "sas.dll" "$work/imports.err" && grep -q "mfplat.dll" "$work/imports.err"'
grep -vix -e sas.dll -e mfplat.dll "$work/imports-v0.10.0" > "$work/imports-corrige"
check "les mêmes imports sans sas.dll ni mfplat.dll acceptés" \
  'sh "$scripts/check-imports.sh" "$work/imports-corrige" > /dev/null'
printf 'kernel32.DLL\r\nUSER32.dll\n\n' > "$work/imports-casse"
check "casse et fins de ligne CRLF ignorées" 'sh "$scripts/check-imports.sh" "$work/imports-casse" > /dev/null'
for dll in mf.dll mfreadwrite.dll evr.dll dcomp.dll; do
  printf 'kernel32.dll\n%s\n' "$dll" > "$work/imports-$dll"
  check "$dll (hors de Server Core ou Windows N) refusée" \
    '! sh "$scripts/check-imports.sh" "$work/imports-$dll" 2> /dev/null'
done
printf 'kernel32.dll\nVCRUNTIME140.dll\n' > "$work/imports-crt"
check "CRT redistribuable refusée avec son message" \
  '! sh "$scripts/check-imports.sh" "$work/imports-crt" 2> "$work/crt.err" && grep -q "CRT redistribuable" "$work/crt.err"'
: > "$work/imports-vide"
check "liste d imports vide refusée (llvm-readobj muet)" \
  '! sh "$scripts/check-imports.sh" "$work/imports-vide" 2> /dev/null'
printf '# commentaire\n\n' > "$work/liste-vide"
check "liste blanche vide refusée" \
  '! sh "$scripts/check-imports.sh" "$work/imports-casse" "$work/liste-vide" 2> /dev/null'
check "la liste blanche ne contient aucune DLL facultative (sas.dll, mfplat.dll, mf*.dll)" \
  '! grep -iqE "^(sas|mf[a-z]*)\.dll" "$scripts/imports-autorisees.txt"'
check "le Dockerfile passe chaque binaire au contrôle des imports" \
  'grep -q "check-imports.sh \"/tmp/imports-\${target}\"" "$scripts/Dockerfile"'

# --- Signature (issue #39) : finalize.sh des trois systèmes -------------------------------------
# Faux binaire PE : en-tête MZ, e_lfanew = 64 (octet 0x3C), « PE\0\0 », Machine (u16 petit-boutiste).
fake_pe() { # <fichier> <machine : 8664|aa64>
  mkdir -p "$(dirname "$1")"
  { printf 'MZ'; head -c 58 /dev/zero; printf '\100\000\000\000'
    printf 'PE\000\000'
    case "$2" in 8664) printf '\144\206' ;; aa64) printf '\144\252' ;; esac
    head -c 64 /dev/zero; } > "$1"
}
win_dist() { # <dossier>
  rm -rf "$1"
  fake_pe "$1/x86_64-pc-windows-msvc/rmm-agent.exe" 8664
  fake_pe "$1/aarch64-pc-windows-msvc/rmm-agent.exe" aa64
}
finalize_win() { sh "$scripts/finalize.sh" "$1" "$root/Cargo.toml" > "$work/finalize.log" 2>&1; }
manifest_field() { node -e 'const m=require(process.argv[1]); console.log(process.argv[2]==="files" ? m.files.map((f)=>f.signed).join(",") : m[process.argv[2]])' "$1/manifest.json" "$2"; }

win_dist "$work/win-nu"
check "Windows sans signature : manifeste et fichiers signed: false" \
  'finalize_win "$work/win-nu" && [ "$(manifest_field "$work/win-nu" signed)" = false ] && [ "$(manifest_field "$work/win-nu" files)" = false,false ]'
# Fausse signature : un marqueur ajouté en fin de fichier ; fausse vérification : le marqueur est là.
printf '%s\n' 'for f do :; done; printf signe >> "$f"' > "$work/sign.sh"
printf '%s\n' 'for f do :; done; [ "$(tail -c 5 "$f")" = signe ]' > "$work/verify.sh"
win_dist "$work/win-sans-verif"
check "Windows : SIGN_COMMAND sans VERIFY_COMMAND refusé, aucun manifeste" \
  '! SIGN_COMMAND="sh $work/sign.sh" finalize_win "$work/win-sans-verif" && [ ! -e "$work/win-sans-verif/manifest.json" ]'
win_dist "$work/win-verif-ko"
check "Windows : signature refusée par VERIFY_COMMAND, aucun manifeste" \
  '! SIGN_COMMAND="sh $work/sign.sh" VERIFY_COMMAND=false finalize_win "$work/win-verif-ko" && [ ! -e "$work/win-verif-ko/manifest.json" ]'
win_dist "$work/win-signe"
check "Windows : signé puis vérifié, manifeste et fichiers signed: true" \
  'SIGN_COMMAND="sh $work/sign.sh" VERIFY_COMMAND="sh $work/verify.sh" finalize_win "$work/win-signe" && [ "$(manifest_field "$work/win-signe" signed)" = true ] && [ "$(manifest_field "$work/win-signe" files)" = true,true ]'
check "Linux : SIGN_COMMAND sans VERIFY_COMMAND refusé" \
  '! SIGN_COMMAND=true sh "$root/build/agent-linux/finalize.sh" "$work/linux-vide" "$root/Cargo.toml" 2> "$work/linux.err" && grep -q VERIFY_COMMAND "$work/linux.err"'
# Linux : la signature couvre les binaires de mise à jour ET les paquets (l'ancienne étape ne signait
# que les paquets). Contrôle du script : les deux listes passent dans la même boucle de signature.
check "Linux : binaires de mise à jour et paquets signés par la même boucle" \
  'grep -q "for file in \$binaries \$packages; do" "$root/build/agent-linux/finalize.sh"'
check "macOS : SIGN_COMMAND sans VERIFY_COMMAND refusé" \
  '! SIGN_COMMAND=true sh "$root/build/agent-macos/finalize.sh" "$work/mac-vide" "$root/Cargo.toml" /dev/null 2> "$work/mac.err" && grep -q VERIFY_COMMAND "$work/mac.err"'
for dockerfile in agent-windows agent-linux agent-macos; do
  check "$dockerfile : aucune commande de signature en argument de construction" \
    '! grep -Eq "^ARG (SIGN|VERIFY)_COMMAND" "$root/build/$dockerfile/Dockerfile"'
done

# --- Signature Azure Artifact Signing (ADR 0032, issue #141) -----------------------------------
win_dist "$work/win-azure"
check "Windows sans signature : manifeste signing: none" \
  'finalize_win "$work/win-nu" && [ "$(manifest_field "$work/win-nu" signing)" = none ]'
check "Windows : signé par Azure, manifeste signing: azure" \
  'SIGNING=azure SIGN_COMMAND="sh $work/sign.sh" VERIFY_COMMAND="sh $work/verify.sh" finalize_win "$work/win-azure" && [ "$(manifest_field "$work/win-azure" signing)" = azure ]'
check "Windows : secret signing (outil quelconque), manifeste signing: custom" \
  '[ "$(manifest_field "$work/win-signe" signing)" = custom ]'
win_dist "$work/win-inconnu"
check "Windows : SIGNING inconnu refusé" \
  '! SIGNING=autre SIGN_COMMAND="sh $work/sign.sh" VERIFY_COMMAND="sh $work/verify.sh" finalize_win "$work/win-inconnu"'
check "check-dist signe : binaires signés par Azure acceptés" 'sh "$scripts/check-dist.sh" signe "$work/win-azure" > /dev/null'
check "check-dist signe : binaires non signés refusés" '! sh "$scripts/check-dist.sh" signe "$work/win-nu" 2> /dev/null'
check "check-dist signe : signature custom refusée" '! sh "$scripts/check-dist.sh" signe "$work/win-signe" 2> /dev/null'
sed 's/"signed": true}/"signed": false}/' "$work/win-azure/manifest.json" > "$work/partiel.json"
mkdir -p "$work/win-partiel" && cp "$work/partiel.json" "$work/win-partiel/manifest.json"
check "check-dist signe : binaires non signés sous un manifeste signing: azure refusés" \
  '! sh "$scripts/check-dist.sh" signe "$work/win-partiel" 2> /dev/null'

# Racine Microsoft versionnée = celle qu'annonce signature-azure.conf.
. "$scripts/signature-azure.conf"
root_sha=$(openssl x509 -in "$scripts/microsoft-identity-verification-root-2020.pem" -outform DER | sha256sum | cut -d' ' -f1 | tr 'abcdef' 'ABCDEF')
check "racine Microsoft Identity Verification 2020 : SHA-256 attendu" '[ "$root_sha" = "$SIGNING_ROOT_SHA256" ]'
check "signature-azure.conf : profil pulsemyit-signing/pulsemyit-public, signataire PULSE MyIT, horodatage" \
  '[ "$SIGNING_ACCOUNT/$SIGNING_PROFILE" = pulsemyit-signing/pulsemyit-public ] && [ "$SIGNING_SUBJECT_CN" = "PULSE MyIT" ] && [ -n "$SIGNING_TSA_URL" ]'

# verify.sh : osslsigncode simulé, qui rend une sortie relevée sur osslsigncode 2.16 (2026-12-10).
mkdir -p "$work/bin"
cat > "$work/bin/osslsigncode" <<'FAKE'
#!/bin/sh
printf '%s\n' "$@" > "$FAKE_DIR/ossl.args"
cat "$FAKE_DIR/ossl.out"
exit "${FAKE_OSSL_CODE:-0}"
FAKE
chmod +x "$work/bin/osslsigncode"
cat > "$work/ossl-ok" <<'OUT'
PE checksum   : 00104960

Signature Index: 0  (Primary Signature)

Message digest algorithm  : SHA256
Current message digest    : F4166948F7ADAFA71E45C7CA5D30D97F78F382ECF1E3C8E4767B1EC1770CD52F 
Calculated message digest : F4166948F7ADAFA71E45C7CA5D30D97F78F382ECF1E3C8E4767B1EC1770CD52F 

Signer's certificate:
	------------------
	Signer #0:
		Subject: CN=PULSE MyIT,O=PULSE MyIT,L=Clisson,C=FR
		Issuer : CN=Microsoft ID Verified CS EOC CA 01,O=Microsoft Corporation,C=US

Message digest algorithm: SHA256

Countersignatures:
	Timestamp time: Dec 10 11:05:40 2026 GMT
	Signing time: N/A
	Hash Algorithm: sha256

Timestamp verified using:
	------------------
	Signer #0:
		Subject: CN=Microsoft Public RSA Time Stamping Authority,OU=nShield TSS ESN:7B1A-05E0-D947,OU=Microsoft Ireland Operations Limited,O=Microsoft Corporation,L=Redmond,ST=Washington,C=US
Timestamp Server Signature CRL verification: ok
Timestamp serial number: 6B12C1630B15
Timestamp Server Signature verification: ok
Signature verification time: Dec 10 11:05:40 2026 GMT
Signing certificate chain verified using:
	------------------
	Signer #0:
		Subject: CN=PULSE MyIT,O=PULSE MyIT,L=Clisson,C=FR
Signature verification: ok

Number of verified signatures: 1
Succeeded
OUT
fake_verify() { # <sortie simulée> [code] : verify.sh sur un binaire quelconque
  cp "$1" "$work/ossl.out"
  FAKE_DIR="$work" FAKE_OSSL_CODE="${2:-0}" PATH="$work/bin:$PATH" sh "$scripts/verify.sh" "$work/win-nu/x86_64-pc-windows-msvc/rmm-agent.exe" > "$work/verify.log" 2>&1
}
check "verify.sh : signature PULSE MyIT horodatée acceptée" 'fake_verify "$work/ossl-ok"'
check "verify.sh : racine Microsoft passée à osslsigncode pour la chaîne et l horodatage" \
  'grep -c "microsoft-identity-verification-root-2020.pem" "$work/ossl.args" | grep -qx 2'
sed 's/CN=PULSE MyIT,O=PULSE MyIT,L=Clisson,C=FR/CN=Autre editeur,O=Autre,C=FR/' "$work/ossl-ok" > "$work/ossl-autre"
check "verify.sh : autre signataire refusé" '! fake_verify "$work/ossl-autre" && grep -q "seul CN=PULSE MyIT" "$work/verify.log"'
sed '0,/CN=PULSE MyIT,O=PULSE MyIT/s//CN=PULSE MyIT Bis,O=PULSE MyIT/' "$work/ossl-ok" > "$work/ossl-prefixe"
check "verify.sh : CN qui commence par PULSE MyIT refusé" '! fake_verify "$work/ossl-prefixe"'
sed '0,/CN=PULSE MyIT,O=PULSE MyIT/s//CN=Autre,CN=PULSE MyIT,O=PULSE MyIT/' "$work/ossl-ok" > "$work/ossl-deux-cn"
check "verify.sh : deux CN refusés" '! fake_verify "$work/ossl-deux-cn"'
grep -v -e '^Countersignatures' -e 'Timestamp' "$work/ossl-ok" | sed 's/^Signature verification: ok$/Timestamp is not available\nSignature verification: ok/' > "$work/ossl-sans-ts"
check "verify.sh : signature sans horodatage refusée" '! fake_verify "$work/ossl-sans-ts"'
sed 's/^Timestamp Server Signature verification: ok$/Timestamp Server Signature verification: failed/; s/^Succeeded$/Failed/' "$work/ossl-ok" > "$work/ossl-ts-ko"
check "verify.sh : horodatage refusé, même avec un code de sortie 0 (osslsigncode#509)" '! fake_verify "$work/ossl-ts-ko" 0'
sed 's/^Signature verification: ok$/Signature verification: failed/' "$work/ossl-ok" > "$work/ossl-chaine-ko"
check "verify.sh : chaîne refusée, même avec un code de sortie 0" '! fake_verify "$work/ossl-chaine-ko" 0'
{ sed '/^Succeeded$/d' "$work/ossl-ok"; echo "Signature Index: 1  (Unauthenticated Attribute)"; echo "Succeeded"; } > "$work/ossl-deux"
check "verify.sh : deux signatures refusées" '! fake_verify "$work/ossl-deux"'
check "verify.sh : code de sortie non nul refusé" '! fake_verify "$work/ossl-ok" 1'
printf 'No signature found\nFailed\n' > "$work/ossl-nu"
check "verify.sh : binaire non signé refusé" '! fake_verify "$work/ossl-nu" 1'
check "verify.sh : sortie qui ne conclut pas Succeeded refusée" \
  'sed "/^Succeeded$/d" "$work/ossl-ok" > "$work/ossl-sans-fin" && ! fake_verify "$work/ossl-sans-fin"'

# sign.sh : jsign simulé (java) ; les trois valeurs arrivent par l'environnement, jamais en argument, et
# sont masquées dans le journal, même quand jsign les cite.
mkdir -p "$work/secrets"
printf '%s\n' "tenant-0f1e2d3c" > "$work/secrets/azure_tenant_id"
printf '%s\n' "client-4b5a6978" > "$work/secrets/azure_client_id"
printf '%s' "s3cr3t~valeur.CLIENT" > "$work/secrets/azure_client_secret"
cat > "$work/bin/java" <<'FAKE'
#!/bin/sh
printf '%s\n' "$@" > "$FAKE_DIR/java.args"
printf '%s|%s|%s\n' "$AZURE_TENANT_ID" "$AZURE_CLIENT_ID" "$AZURE_CLIENT_SECRET" > "$FAKE_DIR/java.env"
echo "AADSTS7000215: Invalid client secret for app $AZURE_CLIENT_ID in tenant $AZURE_TENANT_ID ($AZURE_CLIENT_SECRET)"
for f do :; done
[ "${FAKE_JAVA_CODE:-0}" = 0 ] && printf signe >> "$f"
exit "${FAKE_JAVA_CODE:-0}"
FAKE
chmod +x "$work/bin/java"
cp "$work/win-nu/x86_64-pc-windows-msvc/rmm-agent.exe" "$work/a-signer.exe"
fake_sign() { FAKE_DIR="$work" FAKE_JAVA_CODE="${1:-0}" SIGNING_SECRETS_DIR="$work/secrets" PATH="$work/bin:$PATH" \
  sh "$scripts/sign.sh" "$work/a-signer.exe" > "$work/sign.log" 2>&1; }
check "sign.sh : jsign appelé, binaire modifié" 'fake_sign && [ "$(tail -c 5 "$work/a-signer.exe")" = signe ]'
check "sign.sh : profil, horodatage RFC 3161 et --replace" \
  'grep -qx "pulsemyit-signing/pulsemyit-public" "$work/java.args" && grep -qx TRUSTEDSIGNING "$work/java.args" && grep -qx RFC3161 "$work/java.args" && grep -qx -- --replace "$work/java.args" && grep -qx "http://timestamp.acs.microsoft.com" "$work/java.args"'
check "sign.sh : identifiants par l environnement, sans fin de ligne" \
  '[ "$(cat "$work/java.env")" = "tenant-0f1e2d3c|client-4b5a6978|s3cr3t~valeur.CLIENT" ]'
check "sign.sh : aucune valeur secrète en argument" \
  '! grep -q -e tenant-0f1e2d3c -e client-4b5a6978 -e "s3cr3t~valeur" "$work/java.args"'
check "sign.sh : journal masqué" \
  '! grep -q -e tenant-0f1e2d3c -e client-4b5a6978 -e "s3cr3t~valeur" "$work/sign.log" && grep -q "app \*\*\* in tenant \*\*\* (\*\*\*)" "$work/sign.log"'
check "sign.sh : échec de jsign remonté, journal masqué" \
  '! fake_sign 1 && grep -q "jsign a échoué" "$work/sign.log" && ! grep -q "s3cr3t~valeur" "$work/sign.log"'
rm "$work/secrets/azure_client_secret"
check "sign.sh : secret manquant refusé" '! fake_sign'
check "Dockerfile Windows : secrets Azure montés par BuildKit, jamais en argument de construction" \
  'grep -q "mount=type=secret,id=azure_client_secret" "$scripts/Dockerfile" && ! grep -Eqi "^ARG .*(AZURE|SECRET|TENANT|CLIENT)" "$scripts/Dockerfile"'
check "Dockerfile Windows : jsign et osslsigncode vérifiés par SHA-256" \
  '[ "$(grep -c "sha256sum -c -" "$scripts/Dockerfile")" -ge 2 ] && grep -q "^ARG JSIGN_SHA256=[0-9a-f]\{64\}$" "$scripts/Dockerfile" && grep -q "^ARG OSSLSIGNCODE_SHA256=[0-9a-f]\{64\}$" "$scripts/Dockerfile"'
# --- Étape à secrets isolée de la compilation (issue #291) -------------------------------------
isolated() { sh "$scripts/check-etape-secrets.sh" "$1" > /dev/null 2>&1; }
check "Dockerfile Windows : les secrets vont à une étape neuve, isolée de la compilation" 'isolated "$scripts/Dockerfile"'
# Chaque régression est fabriquée depuis le vrai Dockerfile ; `cmp` prouve que la modification a pris.
regression() { # <description> <expression sed>
  sed "$2" "$scripts/Dockerfile" > "$work/Dockerfile.regression"
  check "étape à secrets : $1" \
    '! cmp -s "$scripts/Dockerfile" "$work/Dockerfile.regression" && ! isolated "$work/Dockerfile.regression"'
}
regression "signature dans l étape de compilation (forme d avant #291) refusée" '/^FROM .* AS sign$/d; /^COPY --from=builder/d'
regression "étape dérivée de builder refusée" 's/^FROM .* AS sign$/FROM builder AS sign/'
regression "image de base sans empreinte refusée" 's/^FROM \(.*\)@sha256:.* AS sign$/FROM \1 AS sign/'
regression "autre chemin de builder copié refusé" 's|^COPY --from=builder /out/ /out/$|&\nCOPY --from=builder /usr/local/ /usr/local/|'
regression "autre étape montée refusée" 's|^RUN --mount=type=secret,id=signing|RUN --mount=type=bind,from=builder,target=/b --mount=type=secret,id=signing|'
regression "cargo appelé refusé" 's|^COPY --from=builder /out/ /out/$|&\nRUN cargo --version|'
regression "secret de signature monté aussi dans builder refusé" 's|^RUN cargo fetch --locked$|RUN --mount=id=azure_client_secret,type=secret cargo fetch --locked|'
regression "Dockerfile sans aucun secret refusé (contrôle sans objet)" 's/type=secret/type=tmpfs/'
sed 's|^RUN cargo fetch --locked$|RUN --mount=type=secret,id=cache cargo fetch --locked|' "$scripts/Dockerfile" > "$work/Dockerfile.cache"
check "étape à secrets : un secret étranger à la signature n est pas visé par ce contrôle" \
  '! cmp -s "$scripts/Dockerfile" "$work/Dockerfile.cache" && isolated "$work/Dockerfile.cache"'
# Les montages du cache de compilation (étape builder, docs/exploitation/ci-cache-rust.md) sont ôtés avant la
# recherche ; tout autre secret compte.
checked_before_secrets() {
  sed 's/--mount=type=secret,id=sccache_[a-z]*,required=false//g' "$1" \
    | awk '/^RUN sh .*check-a-signer.sh \/out/ { seen = NR } /mount=type=secret/ && !s { s = NR } END { exit !(seen && s && seen < s) }'
}
check "Dockerfile Windows : entrées de la signature contrôlées avant le montage des secrets" \
  'checked_before_secrets "$scripts/Dockerfile"'
sed 's|^RUN cargo fetch --locked$|RUN --mount=type=secret,id=signing cargo fetch --locked|' "$scripts/Dockerfile" > "$work/Dockerfile.avant"
check "Dockerfile Windows : secret de signature monté avant ce contrôle refusé" \
  '! cmp -s "$scripts/Dockerfile" "$work/Dockerfile.avant" && ! checked_before_secrets "$work/Dockerfile.avant"'

both="x86_64-pc-windows-msvc aarch64-pc-windows-msvc"
to_sign() { sh "$scripts/check-a-signer.sh" "$work/a-signer" "$both" > /dev/null 2>&1; }
win_dist "$work/a-signer"
check "check-a-signer : un rmm-agent.exe par cible accepté" to_sign
printf x > "$work/a-signer/x86_64-pc-windows-msvc/autre.exe"
check "check-a-signer : binaire en trop refusé" '! to_sign'
win_dist "$work/a-signer"; rm "$work/a-signer/aarch64-pc-windows-msvc/rmm-agent.exe"
check "check-a-signer : binaire manquant refusé" '! to_sign'
ln -s /run/secrets/azure_client_secret "$work/a-signer/aarch64-pc-windows-msvc/rmm-agent.exe"
check "check-a-signer : lien symbolique refusé" '! to_sign'

check "agent-windows.yml : aucun secret dans build-args, garde de signature au tag" \
  '! awk "/build-args: [|]/ { b = 1; next } b && /^ +[A-Z_]+=/ { print; next } { b = 0 }" "$root/.seve/workflows/agent-windows.yml" | grep -q "secrets[.]" && grep -q "check-dist.sh signe dist" "$root/.seve/workflows/agent-windows.yml"'

[ "$failures" = 0 ] || { echo "$failures échec(s)" >&2; exit 1; }
echo "scripts de construction de l'agent Windows : tout est vert"
