#!/bin/sh
# Garde de la ressource VERSIONINFO de rmm-agent.exe (issue #154), écrite par
# crates/agent-windows-host/build.rs : éditeur, produit, nom livré et version attendue.
#
# Appelée deux fois : dans l'image, juste après la compilation et AVANT la signature (Dockerfile), puis
# sur les binaires extraits, signés ou non (check-dist.sh, sur le runner : ni LLVM ni outil PE, du sh
# seulement).
#
# Les chaînes de la ressource sont en UTF-16LE : on retire les octets nuls et on cherche chaque clé
# collée à sa valeur (« CompanyNamePULSE MyIT », « FileVersion0.11.0 »…). Jamais « PULSE MyIT » seul : le
# certificat Authenticode le contient aussi (CN=PULSE MyIT), un exe signé sans ressource passerait.
#
# Usage : check-versioninfo.sh <exe> <version attendue>
set -eu

exe=${1:-}
version=${2:-}
fail() { echo "check-versioninfo : $*" >&2; exit 1; }
[ -n "$exe" ] && [ -n "$version" ] || fail "usage : check-versioninfo.sh <exe> <version attendue>"
[ -f "$exe" ] || fail "$exe absent"

for needle in \
  "VS_VERSION_INFO" \
  "StringFileInfo" \
  "CompanyNamePULSE MyIT" \
  "ProductNamePulse RMM" \
  "FileDescriptionPulse RMM Agent" \
  "OriginalFilenamermm-agent.exe" \
  "FileVersion$version" \
  "ProductVersion$version"
do
  tr -d '\000' < "$exe" | LC_ALL=C grep -aqF "$needle" \
    || fail "$exe : VERSIONINFO absente ou incomplète (« $needle » introuvable)"
done
echo "$exe : VERSIONINFO présente (PULSE MyIT, Pulse RMM, version $version)"
