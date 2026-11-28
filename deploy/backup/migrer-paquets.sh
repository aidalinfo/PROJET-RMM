#!/bin/sh
# Migration d'une instance existante vers le dépôt de paquets séparé (CDC B2) : déplace les paquets du
# volume du serveur (server-data, sous packages/) vers le volume packages-data (RMM_PACKAGES_DIR).
# À lancer UNE fois, après la mise à jour de deploy/ (docker-compose.yml qui déclare packages-data),
# rmm-server arrêté. Relançable : le dépôt est adressé par contenu.
#
#   docker compose stop rmm-server
#   ../backup/migrer-paquets.sh
#   docker compose up -d
#
#   --compose-dir DIR              défaut : ../compose à côté de ce script
#
# Étapes : refus si rmm-server tourne ; `docker compose create rmm-server` (crée le volume
# packages-data et le conteneur avec le nouveau montage, sans démarrer) ; copie de packages/sha256/
# (jamais tmp/) ; droits du service et chaque fichier comparé à son empreinte dans le nouveau volume ;
# nombre de fichiers égal à la source ; seulement alors, suppression de packages/ du volume du serveur.
# Codes de sortie : 0 succès, 1 échec d'une étape, 2 usage, 3 prérequis, 4 intégrité, 5 refus.
# Doc : docs/exploitation/sauvegarde.md § 11.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=deploy/backup/lib.sh
. "$here/lib.sh"

usage() {
  sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
  exit "$EXIT_USAGE"
}

compose_dir=${RMM_COMPOSE_DIR:-$here/../compose}
while [ $# -gt 0 ]; do
  case $1 in
    --compose-dir) [ $# -ge 2 ] || usage; compose_dir=$2; shift 2 ;;
    -h | --help) usage ;;
    *) printf 'option inconnue : %s\n' "$1" >&2; usage ;;
  esac
done

require_tool "$DOCKER"
[ -d "$compose_dir" ] || die "$EXIT_PREREQ" "répertoire compose introuvable : $compose_dir"
cd "$compose_dir"
compose_dir=$(pwd)
[ -f .env ] || die "$EXIT_PREREQ" "$compose_dir/.env introuvable"
grep -q 'packages-data:/var/lib/rmm-packages' docker-compose.yml \
  || die "$EXIT_PREREQ" "docker-compose.yml ne déclare pas le volume packages-data : mettre deploy/ à jour"
TOOLS_IMAGE=$(tools_image)
[ -n "$TOOLS_IMAGE" ] || die "$EXIT_PREREQ" "image outil introuvable (RMM_BACKUP_TOOLS_IMAGE)"
project=$(compose_project)
[ -n "$project" ] || die "$EXIT_PREREQ" "nom du projet compose illisible (docker compose config)"

[ -z "$(dc ps --status running -q rmm-server)" ] \
  || die "$EXIT_REFUSED" "rmm-server tourne : l'arrêter d'abord (docker compose stop rmm-server)"
server_volume=$(compose_volume "$project" server-data)
[ -n "$server_volume" ] || die "$EXIT_PREREQ" "volume server-data du projet $project introuvable"

log "1. volume packages-data et conteneur rmm-server au nouveau montage (docker compose create)"
dc create rmm-server > /dev/null || die "$EXIT_ERROR" "docker compose create rmm-server en échec"
packages_volume=$(compose_volume "$project" packages-data)
[ -n "$packages_volume" ] || die "$EXIT_ERROR" "volume packages-data introuvable après create"

legacy="/data/$LEGACY_PACKAGES_DIR"
if ! tools_sh "$server_volume" ro "test -d $legacy" > /dev/null 2>&1; then
  # Rien à déplacer ; on règle quand même les droits du volume (image antérieure au répertoire créé
  # au compte du service : le volume aurait été créé à root).
  tools_sh "$packages_volume" rw "$PACKAGES_FIX_AND_CHECK" > /dev/null \
    || die "$EXIT_ERROR" "droits du volume $packages_volume"
  log "aucun paquet dans $server_volume ($LEGACY_PACKAGES_DIR/ absent) : rien à déplacer."
  log "Démarrer : docker compose up -d"
  exit "$EXIT_OK"
fi

source_count=$(tools_sh "$server_volume" ro \
  "if [ -d $legacy/$PACKAGES_OBJECTS ]; then find $legacy/$PACKAGES_OBJECTS -type f | wc -l; else echo 0; fi" \
  | tr -d ' ') || die "$EXIT_ERROR" "lecture de $server_volume"
case $source_count in
  '' | *[!0-9]*) die "$EXIT_ERROR" "nombre de paquets illisible dans $server_volume" ;;
esac
log "2. copie de $source_count paquet(s) : $server_volume ($LEGACY_PACKAGES_DIR/$PACKAGES_OBJECTS) → $packages_volume"
status_file=$(mktemp "${TMPDIR:-/tmp}/rmm-migration.XXXXXX")
trap 'rm -f "$status_file"' EXIT
echo 1 > "$status_file"
found=$({ tools_sh "$server_volume" ro "cd $legacy && if [ -d $PACKAGES_OBJECTS ]; then \
    tar -cf - $PACKAGES_OBJECTS; else tar -cf - -T /dev/null; fi"; echo $? > "$status_file"; } \
  | tools_sh "$packages_volume" rw "tar -C /data -xf - && $PACKAGES_FIX_AND_CHECK") \
  || die "$EXIT_INTEGRITY" "copie ou contrôle du dépôt dans $packages_volume en échec : $server_volume \
n'a pas été modifié"
[ "$(cat "$status_file")" = 0 ] || die "$EXIT_ERROR" "lecture des paquets de $server_volume en échec"
case $found in
  '' | *[!0-9]*) die "$EXIT_INTEGRITY" "contrôle du dépôt illisible" ;;
esac
[ "$found" -ge "$source_count" ] || die "$EXIT_INTEGRITY" "$found paquet(s) relus dans \
$packages_volume, $source_count dans la source : $server_volume n'a pas été modifié"
log "  $found paquet(s) dans $packages_volume, chacun conforme à son empreinte"

log "3. suppression de $LEGACY_PACKAGES_DIR/ du volume $server_volume (tmp/ compris)"
tools_sh "$server_volume" rw "rm -rf $legacy" || die "$EXIT_ERROR" "suppression de $legacy en échec"
log "migration terminée. Démarrer : docker compose up -d"
log "puis faire une sauvegarde (sauvegarder.sh) : elle contient désormais paquets.tar.age."
exit "$EXIT_OK"
