#!/bin/sh
# SOURCE.txt de l'image rmm-caddy (issue #257) : même calcul que build/licences/assembler.sh (source-lib.sh, copie
# identique vérifiée par tools/licences/licences.test.mjs), car le contexte de cette image (deploy/compose) ne voit
# pas build/. Dépôt de la release : REPOSITORY (copie engagée, vérifiée contre Cargo.toml par le même test) ;
# hors release : SOURCE_REPOSITORY, jamais de repli vers l'amont.
#
#   GIT_COMMIT=… SOURCE_REF=… [SOURCE_REPOSITORY=…] sh composer-source.sh <dossier des fichiers> <sortie>
set -eu
[ "$#" -eq 2 ] || { echo "usage : composer-source.sh <dossier> <sortie>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
. "$here/source-lib.sh"
cargo_repository=$(tr -d '\n' < "$here/REPOSITORY")
# La version n'est pas connue ici : la cohérence tag / Cargo.toml est vérifiée par le workflow (verifier-tag.sh).
compute_source "" "$cargo_repository"
write_source_txt "$2" rmm-caddy "${tag:-sans tag}" deploy/compose/caddy/Dockerfile
