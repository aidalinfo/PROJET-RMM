#!/bin/sh
# Dernière étape de la construction de l'agent Linux (Dockerfile) :
#   1. contrôle de chaque binaire : en-tête ELF de sa cible (e_machine 0x3e x86_64, 0xb7 aarch64)
#      et version de glibc requise au plus GLIBC_MAX (2.34, Rocky/AlmaLinux 9) ;
#   2. signature, si SIGN_COMMAND est défini (lot 8 reporté : désactivée par défaut), de TOUS les fichiers
#      distribués, binaires de mise à jour (bin/) ET paquets, puis vérification de chacun par
#      VERIFY_COMMAND, obligatoire avec elle (issue #39) : tout signé et vérifié, ou rien, jamais un
#      manifeste partiellement signé (l'ancienne étape ne signait que les paquets) ;
#   3. manifeste manifest.json (nom, chemin, type, architecture, taille, SHA-256 ; version, commit),
#      calculé APRÈS la signature.
# Usage : SIGN_COMMAND=… VERIFY_COMMAND=… GIT_COMMIT=… GLIBC_MAX=2.34 finalize.sh <sortie> <Cargo.toml>
# Les deux commandes reçoivent le chemin du fichier en dernier argument. Dans l'image, elles viennent du
# secret BuildKit `signing`, jamais d'un argument de construction (Dockerfile).
set -eu

out=$1
workspace_manifest=$2
commit=${GIT_COMMIT:-unknown}
glibc_max=${GLIBC_MAX:-2.34}

sign_command=${SIGN_COMMAND:-}
verify_command=${VERIFY_COMMAND:-}
if [ -n "$sign_command" ] && [ -z "$verify_command" ]; then
  echo "SIGN_COMMAND sans VERIFY_COMMAND : une signature non vérifiée n'est jamais déclarée (issue #39)" >&2
  exit 1
fi

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$workspace_manifest" | head -n 1)
[ -n "$version" ] || { echo "version introuvable dans $workspace_manifest" >&2; exit 1; }

# Plus haute version GLIBC_x.y demandée par un binaire (table .gnu.version_r).
glibc_required() {
  readelf -V --wide "$1" | sed -n 's/.*Name: GLIBC_\([0-9][0-9.]*\).*/\1/p' | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1
}

# Vrai si la version $1 est au plus $2.
version_le() {
  [ "$(printf '%s\n%s\n' "$1" "$2" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)" = "$2" ]
}

binaries=$(find "$out/bin" -name rmm-agent -type f | sort)
[ -n "$binaries" ] || { echo "aucun binaire dans $out/bin" >&2; exit 1; }
packages=$(find "$out/packages" -type f \( -name '*.deb' -o -name '*.rpm' \) | sort)
[ -n "$packages" ] || { echo "aucun paquet dans $out/packages" >&2; exit 1; }

signed=false
if [ -z "$sign_command" ]; then
  echo "signature DÉSACTIVÉE (lot 8 reporté) : binaires et paquets NON signés, SIGN_COMMAND vide"
else
  for file in $binaries $packages; do
    before=$(sha256sum "$file" | cut -d' ' -f1)
    echo "signature de $file"
    sh -c "$sign_command \"\$1\"" sign "$file"
    after=$(sha256sum "$file" | cut -d' ' -f1)
    [ "$before" != "$after" ] || { echo "$file : SIGN_COMMAND n'a pas modifié le fichier" >&2; exit 1; }
    echo "vérification de la signature de $file"
    sh -c "$verify_command \"\$1\"" verify "$file" \
      || { echo "$file : VERIFY_COMMAND a refusé la signature" >&2; exit 1; }
  done
  signed=true
fi

entries=""
add_entry() {
  if [ -z "$entries" ]; then entries=$1; else entries="$entries,
$1"; fi
}

for file in $binaries; do
  target=$(basename "$(dirname "$file")")
  case "$target" in
    x86_64-*) expected=3e; arch=x86_64 ;;
    aarch64-*) expected=b7; arch=aarch64 ;;
    *) echo "cible inconnue : $target" >&2; exit 1 ;;
  esac
  [ "$(od -An -t x1 -N 4 "$file" | tr -d ' ')" = "7f454c46" ] || { echo "$file : pas un ELF" >&2; exit 1; }
  machine=$(od -An -t x2 -j 18 -N 2 "$file" | tr -d ' ' | sed 's/^00//')
  [ "$machine" = "$expected" ] || { echo "$file : e_machine 0x$machine, attendu 0x$expected" >&2; exit 1; }
  glibc=$(glibc_required "$file")
  [ -n "$glibc" ] || { echo "$file : aucune version de glibc lue (binaire statique ?)" >&2; exit 1; }
  version_le "$glibc" "$glibc_max" \
    || { echo "$file exige GLIBC_$glibc, au-delà de GLIBC_$glibc_max (Rocky/AlmaLinux 9) : refusé" >&2; exit 1; }
  # Le binaire se distribue nu (mise à jour automatique) : licence et notices tierces y sont embarquées.
  grep -aq 'GNU AFFERO GENERAL PUBLIC LICENSE' "$file" \
    || { echo "$file : texte de l'AGPL non embarqué (issue #257)" >&2; exit 1; }
  grep -aq 'NOTICES-TIERCES (composants Rust)' "$file" \
    || { echo "$file : notices tierces non embarquées (issue #257)" >&2; exit 1; }
  size=$(wc -c < "$file" | tr -d ' ')
  sha=$(sha256sum "$file" | cut -d' ' -f1)
  echo "bin/$target/rmm-agent : $size octets, sha256 $sha, e_machine 0x$machine, GLIBC_$glibc au plus"
  add_entry "$(printf '    {"name": "rmm-agent", "path": "bin/%s/rmm-agent", "kind": "binary", "target": "%s", "arch": "%s", "size": %s, "sha256": "%s", "glibc_required": "%s", "signed": %s}' \
    "$target" "$target" "$arch" "$size" "$sha" "$glibc" "$signed")"
done

for file in $packages; do
  name=$(basename "$file")
  case "$name" in
    *.deb) kind=deb ;;
    *.rpm) kind=rpm ;;
  esac
  case "$name" in
    *amd64*|*x86_64*) arch=x86_64 ;;
    *arm64*|*aarch64*) arch=aarch64 ;;
    *) echo "$name : architecture illisible" >&2; exit 1 ;;
  esac
  # Licence et notices dans le paquet (issue #257) : listing du .deb ; le .rpm est contrôlé à l'installation
  # réelle (test-install.sh), l'image de construction n'ayant pas rpm.
  case "$kind" in
    deb)
      listing=$(dpkg-deb -c "$file")
      for licence_file in LICENSE NOTICE COPYRIGHT.txt SOURCE.txt THIRD-PARTY-NOTICES.txt; do
        printf '%s\n' "$listing" | grep -q " \./usr/share/doc/rmm-agent/$licence_file\$" \
          || { echo "$name : /usr/share/doc/rmm-agent/$licence_file absent du paquet (issue #257)" >&2; exit 1; }
      done
      ;;
  esac
  size=$(wc -c < "$file" | tr -d ' ')
  sha=$(sha256sum "$file" | cut -d' ' -f1)
  echo "packages/$name : $size octets, sha256 $sha"
  add_entry "$(printf '    {"name": "%s", "path": "packages/%s", "kind": "%s", "arch": "%s", "size": %s, "sha256": "%s", "signed": %s}' \
    "$name" "$name" "$kind" "$arch" "$size" "$sha" "$signed")"
done

cat > "$out/manifest.json" <<JSON
{
  "product": "rmm-agent-linux",
  "version": "$version",
  "commit": "$commit",
  "glibc_max": "$glibc_max",
  "signed": $signed,
  "files": [
$entries
  ]
}
JSON
cat "$out/manifest.json"
