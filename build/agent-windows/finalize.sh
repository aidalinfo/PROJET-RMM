#!/bin/sh
# Dernière étape de la construction des binaires Windows (Dockerfile) :
#   1. signature, si SIGN_COMMAND est défini (lot 8, désactivée par défaut), puis VÉRIFICATION de chaque
#      binaire par VERIFY_COMMAND, obligatoire dès que SIGN_COMMAND l'est (issue #39) : `signed: true`
#      n'est écrit qu'après une vérification réussie, jamais sur un simple changement d'empreinte ;
#   2. contrôle de l'en-tête PE de chaque binaire (machine attendue pour sa cible) ;
#   3. manifeste manifest.json (nom, cible, taille, SHA-256, machine PE ; version, commit ; `signed` et
#      `signing` = azure | custom | none, ADR 0032), calculé APRÈS la signature (CDC §4.3 mécanisme 8).
#
# Usage : SIGN_COMMAND=… VERIFY_COMMAND=… SIGNING=azure|custom GIT_COMMIT=… \
#           finalize.sh <sortie> <Cargo.toml du workspace>
# Les deux commandes reçoivent le chemin du binaire en dernier argument ; VERIFY_COMMAND sort en erreur si
# la signature est absente, invalide ou d'un autre signataire. Dans l'image, elles viennent du secret
# BuildKit `signing`, jamais d'un argument de construction (Dockerfile).
# Le répertoire contient <cible>/rmm-agent.exe.
set -eu

out=$1
workspace_manifest=$2
commit=${GIT_COMMIT:-unknown}
sign_command=${SIGN_COMMAND:-}
verify_command=${VERIFY_COMMAND:-}
# Origine de la signature, recopiée dans le manifeste : azure (Azure Artifact Signing, sign.sh), custom
# (secret BuildKit `signing`) ; toujours none sans SIGN_COMMAND.
signing=${SIGNING:-custom}

if [ -n "$sign_command" ] && [ -z "$verify_command" ]; then
  echo "SIGN_COMMAND sans VERIFY_COMMAND : une signature non vérifiée n'est jamais déclarée (issue #39)" >&2
  exit 1
fi

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$workspace_manifest" | head -n 1)
[ -n "$version" ] || { echo "version introuvable dans $workspace_manifest" >&2; exit 1; }

# Machine PE attendue (IMAGE_FILE_HEADER.Machine) pour une cible.
expected_machine() {
  case "$1" in
    x86_64-*) echo "8664" ;;
    aarch64-*) echo "aa64" ;;
    *) echo "cible inconnue : $1" >&2; exit 1 ;;
  esac
}

# Machine lue dans le fichier : e_lfanew (u32 à 0x3C), signature « PE\0\0 », puis Machine (u16).
pe_machine() {
  file=$1
  [ "$(head -c 2 "$file")" = "MZ" ] || { echo "$file : pas d'en-tête MZ" >&2; exit 1; }
  offset=$(od -An -t u4 -j 60 -N 4 "$file" | tr -d ' ')
  signature=$(od -An -t x1 -j "$offset" -N 4 "$file" | tr -d ' ')
  [ "$signature" = "50450000" ] || { echo "$file : signature PE absente" >&2; exit 1; }
  od -An -t x2 -j $((offset + 4)) -N 2 "$file" | tr -d ' '
}

files=$(find "$out" -name '*.exe' -type f | sort)
[ -n "$files" ] || { echo "aucun binaire dans $out" >&2; exit 1; }

signed=false
if [ -z "$sign_command" ]; then
  signing=none
  echo "signature DÉSACTIVÉE : binaires NON signés, SIGN_COMMAND vide (secrets de signature absents, ADR 0032)"
else
  case "$signing" in
    azure|custom) ;;
    *) echo "SIGNING inconnu : « $signing » (azure ou custom)" >&2; exit 1 ;;
  esac
  for file in $files; do
    before=$(sha256sum "$file" | cut -d' ' -f1)
    echo "signature de $file"
    # La commande reçoit le chemin du binaire en dernier argument et doit remplacer toute
    # signature existante.
    sh -c "$sign_command \"\$1\"" sign "$file"
    after=$(sha256sum "$file" | cut -d' ' -f1)
    [ "$before" != "$after" ] || { echo "$file : SIGN_COMMAND n'a pas modifié le binaire" >&2; exit 1; }
    echo "vérification de la signature de $file"
    sh -c "$verify_command \"\$1\"" verify "$file" \
      || { echo "$file : VERIFY_COMMAND a refusé la signature" >&2; exit 1; }
  done
  # Tous les binaires sont signés ET vérifiés : jamais de manifeste partiellement signé.
  signed=true
fi

entries=""
for file in $files; do
  target=$(basename "$(dirname "$file")")
  machine=$(pe_machine "$file")
  expected=$(expected_machine "$target")
  [ "$machine" = "$expected" ] || { echo "$file : machine PE 0x$machine, attendue 0x$expected" >&2; exit 1; }
  size=$(wc -c < "$file" | tr -d ' ')
  sha=$(sha256sum "$file" | cut -d' ' -f1)
  echo "$target/$(basename "$file") : $size octets, sha256 $sha, machine PE 0x$machine"
  entry=$(printf '    {"name": "%s", "path": "%s/%s", "target": "%s", "size": %s, "sha256": "%s", "pe_machine": "0x%s", "signed": %s}' \
    "$(basename "$file")" "$target" "$(basename "$file")" "$target" "$size" "$sha" "$machine" "$signed")
  if [ -z "$entries" ]; then entries=$entry; else entries="$entries,
$entry"; fi
done

cat > "$out/manifest.json" <<JSON
{
  "product": "rmm-agent",
  "version": "$version",
  "commit": "$commit",
  "signed": $signed,
  "signing": "$signing",
  "files": [
$entries
  ]
}
JSON
cat "$out/manifest.json"
