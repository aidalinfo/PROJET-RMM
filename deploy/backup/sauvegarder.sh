#!/bin/sh
# Sauvegarde complète de l'instance (CDC §7.4, B1, B2) : base PostgreSQL, matériel cryptographique du
# serveur (chiffré À PART, destinataire distinct possible), dépôt de paquets, configuration (.env),
# manifeste.
#
#   ./sauvegarder.sh --destination /srv/sauvegardes-rmm --destinataires /etc/rmm/sauvegarde.age.pub \
#     --cle-signature /etc/rmm/sauvegarde-signature
#
# Options (ou variables d'environnement) :
#   --destination DIR              RMM_BACKUP_DIR            répertoire des sauvegardes (obligatoire)
#   --destinataires FICHIER        RMM_BACKUP_RECIPIENTS     clés PUBLIQUES age (age1…) : base, dépôt
#                                                            de paquets et .env
#   --destinataires-materiel F     RMM_BACKUP_KEYS_RECIPIENTS  clés publiques pour le matériel
#                                                            cryptographique (défaut : les mêmes)
#   --cle-signature FICHIER        RMM_BACKUP_SIGNING_KEY    clé PRIVÉE OpenSSH (ed25519, sans phrase
#                                                            de passe, 0600) qui signe le manifeste
#                                                            (obligatoire ; sa clé publique est gardée
#                                                            HORS du serveur pour la restauration)
#   --conserver N                  RMM_BACKUP_KEEP           sauvegardes gardées (défaut 14)
#   --compose-dir DIR              RMM_COMPOSE_DIR           défaut : ../compose à côté de ce script
#
# Produit DIR/rmm-AAAAMMJJTHHMMSSZ/ : base.dump.age, materiel-crypto.tar.age (fichiers d'identité
# seuls), paquets.tar.age (volume packages-data, sans tmp/), configuration.env.age, manifeste.txt,
# manifeste.txt.sig (signature). Aucune clé privée age n'est lue ni acceptée sur le
# serveur ; aucun secret n'est affiché.
# Codes de sortie : 0 succès, 1 échec d'une étape, 2 usage, 3 prérequis, 4 intégrité, 5 refus.
# Doc : docs/exploitation/sauvegarde.md.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=deploy/backup/lib.sh
. "$here/lib.sh"

usage() {
  sed -n '2,27p' "$0" | sed 's/^# \{0,1\}//'
  exit "$EXIT_USAGE"
}

dest=${RMM_BACKUP_DIR:-}
recipients=${RMM_BACKUP_RECIPIENTS:-}
keys_recipients=${RMM_BACKUP_KEYS_RECIPIENTS:-}
signing_key=${RMM_BACKUP_SIGNING_KEY:-}
keep=${RMM_BACKUP_KEEP:-14}
compose_dir=${RMM_COMPOSE_DIR:-$here/../compose}

while [ $# -gt 0 ]; do
  case $1 in
    --destination) [ $# -ge 2 ] || usage; dest=$2; shift 2 ;;
    --destinataires) [ $# -ge 2 ] || usage; recipients=$2; shift 2 ;;
    --destinataires-materiel) [ $# -ge 2 ] || usage; keys_recipients=$2; shift 2 ;;
    --cle-signature) [ $# -ge 2 ] || usage; signing_key=$2; shift 2 ;;
    --conserver) [ $# -ge 2 ] || usage; keep=$2; shift 2 ;;
    --compose-dir) [ $# -ge 2 ] || usage; compose_dir=$2; shift 2 ;;
    -h | --help) usage ;;
    *) printf 'option inconnue : %s\n' "$1" >&2; usage ;;
  esac
done

[ -n "$dest" ] || { printf 'erreur : --destination manquant\n' >&2; usage; }
[ -n "$recipients" ] || { printf 'erreur : --destinataires manquant\n' >&2; usage; }
[ -n "$signing_key" ] || { printf 'erreur : --cle-signature manquant\n' >&2; usage; }
[ -n "$keys_recipients" ] || keys_recipients=$recipients
case $keep in
  '' | *[!0-9]*) die "$EXIT_USAGE" "--conserver attend un entier positif" ;;
esac
[ "$keep" -ge 1 ] || die "$EXIT_USAGE" "--conserver doit valoir au moins 1"

require_tool openssl
require_tool age "https://age-encryption.org, paquet « age » de Debian"
require_tool ssh-keygen "paquet openssh-client"
require_tool "$DOCKER"
check_recipients_file "$recipients"
check_recipients_file "$keys_recipients"
recipients=$(cd "$(dirname "$recipients")" && pwd)/${recipients##*/}
keys_recipients=$(cd "$(dirname "$keys_recipients")" && pwd)/${keys_recipients##*/}
check_signing_key "$signing_key"
signing_key=$(cd "$(dirname "$signing_key")" && pwd)/${signing_key##*/}

umask 077
mkdir -p "$dest"
dest=$(cd "$dest" && pwd)

[ -d "$compose_dir" ] || die "$EXIT_PREREQ" "répertoire compose introuvable : $compose_dir"
cd "$compose_dir"
compose_dir=$(pwd)
[ -f .env ] || die "$EXIT_PREREQ" "$compose_dir/.env introuvable"

project=$(compose_project)
[ -n "$project" ] || die "$EXIT_PREREQ" "nom du projet compose illisible (docker compose config)"
TOOLS_IMAGE=$(tools_image)
[ -n "$TOOLS_IMAGE" ] || die "$EXIT_PREREQ" "image outil introuvable (RMM_BACKUP_TOOLS_IMAGE)"

[ -n "$(dc ps --status running -q db)" ] || die "$EXIT_PREREQ" "le service db ne tourne pas"
server_volume=$(compose_volume "$project" server-data)
[ -n "$server_volume" ] || die "$EXIT_PREREQ" "volume server-data du projet $project introuvable"

# Dépôt de paquets : volume packages-data (RMM_PACKAGES_DIR). Ancienne disposition (paquets sous
# packages/ du volume du serveur) : sauvegardée telle quelle tant que le volume n'existe pas ; refusée
# s'il existe déjà, car rmm-server sert alors un dépôt vide (migration à terminer).
packages_volume=$(compose_volume "$project" packages-data)
legacy=$(tools_sh "$server_volume" ro \
  "ls -A /data/$LEGACY_PACKAGES_DIR/$PACKAGES_OBJECTS 2>/dev/null | head -n 1") || legacy=""
if [ -n "$packages_volume" ]; then
  [ -z "$legacy" ] || die "$EXIT_PREREQ" "des paquets sont encore dans $server_volume \
($LEGACY_PACKAGES_DIR/) alors que le volume $packages_volume existe : rmm-server ne les voit plus. \
Terminer la migration (migrer-paquets.sh, docs/exploitation/sauvegarde.md § 11)"
  packages_from=$packages_volume
  packages_root=/data
  packages_source=volume
else
  warn "volume packages-data absent : paquets lus dans $server_volume ($LEGACY_PACKAGES_DIR/), \
ancienne disposition. Migrer (docs/exploitation/sauvegarde.md § 11)"
  packages_from=$server_volume
  packages_root=/data/$LEGACY_PACKAGES_DIR
  packages_source=donnees-serveur
fi

stamp=$(date -u +%Y%m%dT%H%M%SZ)
final="$dest/rmm-$stamp"
[ ! -e "$final" ] || die "$EXIT_ERROR" "$final existe déjà"
work="$dest/.rmm-$stamp.partiel"
status_file=$(mktemp "${TMPDIR:-/tmp}/rmm-sauvegarde.XXXXXX")
# shellcheck disable=SC2329 # appelée par trap
cleanup() { rm -rf "$work" "$status_file"; }
trap cleanup EXIT
trap 'exit 130' INT TERM
mkdir "$work"

log "sauvegarde de l'instance (projet $project) vers $final"

# 1. Base : vidage cohérent (une transaction) au format personnalisé, par le superutilisateur sur la
#    socket locale du conteneur (aucun mot de passe en argument ni dans l'environnement de l'hôte),
#    chiffré au fil de l'eau : aucun vidage en clair sur le disque. Le code de pg_dump est récupéré
#    par un fichier d'état (pas de pipefail en POSIX).
log "1/5 base PostgreSQL (pg_dump --format=custom)"
echo 1 > "$status_file"
if ! { dc exec -T db pg_dump --username=postgres --format=custom --dbname=rmm; \
    echo $? > "$status_file"; } | age --encrypt -R "$recipients" -o "$work/$DUMP_FILE"; then
  die "$EXIT_ERROR" "chiffrement du vidage en échec"
fi
[ "$(cat "$status_file")" = 0 ] || die "$EXIT_ERROR" "pg_dump en échec (voir ci-dessus)"

# 2. Matériel cryptographique : empreintes d'abord (contrôle, sans contenu de clé), puis archive tar
#    produite dans un conteneur outil sans réseau, chiffrée vers ses destinataires propres.
log "2/5 matériel cryptographique (volume $server_volume)"
material=$(volume_material "$server_volume") \
  || die "$EXIT_PREREQ" "$SERVER_KEY absente ou invalide dans $server_volume : rien à sauvegarder"
key_sha=${material% *}
cert_sha=${material#* }
running_fp=""
if [ -n "$(dc ps --status running -q rmm-server)" ]; then
  running_fp=$(dc exec -T rmm-server /usr/local/bin/rmm-server cert-fingerprint 2>/dev/null \
    | tr -d '\r' | tail -n 1) || running_fp=""
fi
if [ "$cert_sha" = - ]; then
  # Certificat fourni (RMM_AGENT_TLS_CERT) : hors du volume, à sauvegarder par l'exploitant.
  is_sha256 "$running_fp" \
    || die "$EXIT_PREREQ" "pas de $TLS_CERT dans le volume et rmm-server arrêté : empreinte inconnue"
  warn "certificat de l'écouteur agents FOURNI (hors volume) : le sauvegarder vous-même avec sa clé"
  cert_source=fourni
  cert_sha=$running_fp
else
  cert_source=volume
  if [ -n "$running_fp" ] && [ "$running_fp" != "$cert_sha" ]; then
    die "$EXIT_INTEGRITY" "rmm-server présente l'empreinte $running_fp, le volume $cert_sha"
  fi
fi
echo 1 > "$status_file"
# Fichiers d'identité seuls (liste fermée) : ni paquets, ni tmp/, ni rien d'autre du volume.
if ! { tools_sh "$server_volume" ro "cd /data && for f in $IDENTITY_FILES; do \
    [ ! -e \"\$f\" ] || echo \"\$f\"; done | xargs tar -cf -"; \
    echo $? > "$status_file"; } | age --encrypt -R "$keys_recipients" -o "$work/$KEYS_FILE"; then
  die "$EXIT_ERROR" "chiffrement du matériel cryptographique en échec"
fi
[ "$(cat "$status_file")" = 0 ] || die "$EXIT_ERROR" "archive du matériel cryptographique en échec"

# 3. Dépôt de paquets : fichiers de contenu (sha256/), jamais tmp/ (envois en cours), chiffrés vers les
#    destinataires de la base. La liste est arrêtée avant l'archive ; son nombre (dernière ligne de la
#    sortie d'erreur du conteneur) va au manifeste.
log "3/5 dépôt de paquets ($packages_from)"
packages_err=$(mktemp "${TMPDIR:-/tmp}/rmm-paquets.XXXXXX")
# shellcheck disable=SC2016 # développé dans le conteneur outil
packages_tar='list=$(mktemp) || exit 1
if cd "$1" 2>/dev/null && [ -d "$2" ]; then find "$2" -type f > "$list"; fi
tar -cf - -T "$list" && wc -l < "$list" >&2
rc=$?; rm -f "$list"; exit "$rc"'
echo 1 > "$status_file"
if ! { tools_sh "$packages_from" ro "sh -c '$packages_tar' tar $packages_root $PACKAGES_OBJECTS" \
    2> "$packages_err"; echo $? > "$status_file"; } \
  | age --encrypt -R "$recipients" -o "$work/$PACKAGES_FILE"; then
  cat "$packages_err" >&2; rm -f "$packages_err"
  die "$EXIT_ERROR" "chiffrement du dépôt de paquets en échec"
fi
packages_count=$(tail -n 1 "$packages_err" | tr -d ' ')
if [ "$(cat "$status_file")" != 0 ]; then
  cat "$packages_err" >&2; rm -f "$packages_err"
  die "$EXIT_ERROR" "archive du dépôt de paquets en échec"
fi
rm -f "$packages_err"
case $packages_count in
  '' | *[!0-9]*) die "$EXIT_ERROR" "nombre de paquets illisible" ;;
esac
log "  $packages_count fichier(s) de paquet"

# 4. Configuration.
log "4/5 configuration (.env)"
age --encrypt -R "$recipients" -o "$work/$ENV_FILE" < .env \
  || die "$EXIT_ERROR" "chiffrement de .env en échec"

# 5. Manifeste.
log "5/5 manifeste"
{
  printf 'format=%s\n' "$BACKUP_FORMAT"
  printf 'cree_le=%s\n' "$(utc_now)"
  printf 'projet_compose=%s\n' "$project"
  rev=$(git -C "$compose_dir" rev-parse --short=12 HEAD 2>/dev/null || true)
  # Copie du dépôt sans git (archive du commit) : valeur explicite, jamais une absence silencieuse.
  printf 'version_depot=%s\n' "${rev:-inconnue}"
  for id in $(dc ps -q); do
    "$DOCKER" inspect -f \
      'image={{index .Config.Labels "com.docker.compose.service"}} {{.Config.Image}} {{.Image}}' "$id"
  done
  printf 'certificat_agents_source=%s\n' "$cert_source"
  printf 'certificat_agents_sha256=%s\n' "$cert_sha"
  printf 'cle_identite_sha256=%s\n' "$key_sha"
  printf 'paquets_source=%s\n' "$packages_source"
  printf 'paquets_nombre=%s\n' "$packages_count"
} > "$work/$MANIFEST"
for name in "$DUMP_FILE" "$KEYS_FILE" "$PACKAGES_FILE" "$ENV_FILE"; do
  manifest_add_file "$work" "$name" || die "$EXIT_ERROR" "empreinte de $name"
done
# Signature (authenticité) : le manifeste couvre les empreintes des fichiers chiffrés. Relue aussitôt
# avec la clé publique dérivée de la clé de signature.
sign_manifest "$work" "$signing_key"
self_pub=$(mktemp "${TMPDIR:-/tmp}/rmm-signature.XXXXXX")
ssh-keygen -y -f "$signing_key" > "$self_pub" 2>/dev/null < /dev/null \
  || { rm -f "$self_pub"; die "$EXIT_PREREQ" "clé publique de $signing_key illisible (phrase de passe ?)"; }
(verify_signature "$work" "$self_pub" > /dev/null) || { rm -f "$self_pub"; exit "$EXIT_INTEGRITY"; }
rm -f "$self_pub"
chmod 600 "$work"/*

# Relecture avant de publier la sauvegarde et avant toute rotation.
verify_manifest "$work" > /dev/null
mv "$work" "$final"
log "sauvegarde terminée : $final"
log "empreinte du certificat agents : $cert_sha"
# Déclaration au serveur (écran « Serveur » de la console, journal de l'instance) : meilleur effort.
# La sauvegarde est déjà complète : un serveur arrêté ou un refus ne change pas le code de sortie.
size_kib=$(du -sk "$final" 2>/dev/null | cut -f1) || size_kib=""
case $size_kib in
  '' | *[!0-9]*) size_args="" ;;
  *) size_args="--size-bytes $((size_kib * 1024))" ;;
esac
# shellcheck disable=SC2086 # size_args : vide, ou option et valeur numérique
if [ -n "$(dc ps --status running -q rmm-server)" ] \
  && dc exec -T rmm-server /usr/local/bin/rmm-server record-backup --name "${final##*/}" \
    --packages "$packages_count" $size_args > /dev/null; then
  log "sauvegarde déclarée au serveur (écran « Serveur » de la console)"
else
  warn "sauvegarde non déclarée au serveur (rmm-server arrêté ou refus) : la console ne l'affichera pas"
fi
rotate_backups "$dest" "$keep"
log "à faire : copier $final HORS du serveur ; tester la restauration (verifier.sh --identite …)."
exit "$EXIT_OK"
