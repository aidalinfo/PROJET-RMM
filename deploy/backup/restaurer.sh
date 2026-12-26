#!/bin/sh
# Restauration de l'instance sur une pile VIERGE (CDC §7.4, B2, B3 ; lot 11 : « une sauvegarde non
# restaurée n'est pas une sauvegarde »).
#
#   ./restaurer.sh --identite /media/cle/rmm-sauvegarde.age.key \
#     --cle-publique-signature /media/cle/rmm-sauvegarde-signature.pub /chemin/rmm-20261127T023000Z
#   ./restaurer.sh --materiel-seul --identite … --cle-publique-signature … /chemin/rmm-…
#                                                                      matériel seul, dans la pile
#   ./restaurer.sh --materiel-seul --essai --identite … --cle-publique-signature … /chemin/rmm-…
#                                                                      essai isolé du matériel (B2)
#
#   --identite FICHIER             clé PRIVÉE age de la base, du dépôt de paquets et de .env (apportée le
#                                  temps de la restauration, puis retirée)
#   --cle-publique-signature F     clé PUBLIQUE SSH de confiance (RMM_BACKUP_SIGNING_PUBKEY), copie
#                                  gardée par l'opérateur HORS de la sauvegarde : la signature du
#                                  manifeste est vérifiée avant tout (refus sinon)
#   --sans-signature               accepte un manifeste non signé ou invérifiable (sauvegarde antérieure
#                                  à la signature, clé publique perdue) : DANGEREUX, la provenance des
#                                  fichiers n'est plus prouvée. La restauration s'arrête après
#                                  l'affichage des images de la configuration : relancer avec
#                                  --confirmer-images EMPREINTE une fois ces images vérifiées
#   --confirmer-images EMPREINTE   avec --sans-signature : empreinte de la liste d'images affichée par
#                                  le premier passage (preuve que c'est CETTE liste qui a été vérifiée)
#   --age-max JOURS                âge maximal de la sauvegarde (date signée `cree_le`), défaut 30 :
#                                  une sauvegarde plus ancienne ramènerait des membres retirés, des
#                                  machines désactivées, des jetons révoqués ; refus au-delà
#   --identite-materiel FICHIER    clé privée du matériel cryptographique, si elle est distincte
#   --materiel-seul                ne restaure que le matériel cryptographique (ni base, ni .env, ni
#                                  dépôt de paquets : le volume packages-data n'est pas touché)
#   --essai                        avec --materiel-seul : volume jetable, contrôle par le vrai binaire
#                                  `rmm-server cert-fingerprint`, puis suppression du volume
#   --image-serveur IMAGE          image rmm-server de l'essai (défaut : RMM_SERVER_IMAGE, sinon
#                                  l'image rmm-server inscrite au manifeste signé (référence, puis
#                                  identifiant), sinon celle du .env, sinon rmm-server:local ; la
#                                  première présente sur l'hôte)
#   --compose-dir DIR              défaut : ../compose à côté de ce script
#
# Restauration complète, dans l'ordre : contrôle de la sauvegarde (signature du manifeste, manifeste,
# empreintes, déchiffrement d'essai) ; .env (images qu'il désigne affichées) ; `docker compose create`
# (volumes et conteneurs, rien ne démarre) ; matériel cryptographique dans le volume du serveur AVANT
# tout démarrage de rmm-server (sinon il en créerait un nouveau et le parc ne se reconnecterait plus) ;
# dépôt de paquets dans le volume packages-data (chaque fichier comparé à son empreinte) ; base, puis
# sessions de la console purgées (chacun se reconnecte) ; démarrage ; contrôle de l'empreinte du
# certificat agents servie par rmm-server contre le manifeste.
# Fraîcheur : la date signée `cree_le` doit correspondre au nom du répertoire (`rmm-<date>`) et ne pas
# dépasser --age-max jours (restauration complète).
# Codes de sortie : 0 succès, 1 échec d'une étape, 2 usage, 3 prérequis, 4 intégrité, 5 refus.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=deploy/backup/lib.sh
. "$here/lib.sh"

usage() {
  sed -n '2,47p' "$0" | sed 's/^# \{0,1\}//'
  exit "$EXIT_USAGE"
}

identity=""
keys_identity=""
signing_pub=${RMM_BACKUP_SIGNING_PUBKEY:-}
unsigned_ok=0
confirmed_images=""
max_age_days=30
material_only=0
trial=0
server_image=${RMM_SERVER_IMAGE:-}
compose_dir=${RMM_COMPOSE_DIR:-$here/../compose}
backup=""
while [ $# -gt 0 ]; do
  case $1 in
    --identite) [ $# -ge 2 ] || usage; identity=$2; shift 2 ;;
    --identite-materiel) [ $# -ge 2 ] || usage; keys_identity=$2; shift 2 ;;
    --cle-publique-signature) [ $# -ge 2 ] || usage; signing_pub=$2; shift 2 ;;
    --sans-signature) unsigned_ok=1; shift ;;
    --confirmer-images) [ $# -ge 2 ] || usage; confirmed_images=$2; shift 2 ;;
    --age-max) [ $# -ge 2 ] || usage; max_age_days=$2; shift 2 ;;
    --materiel-seul) material_only=1; shift ;;
    --essai) trial=1; shift ;;
    --image-serveur) [ $# -ge 2 ] || usage; server_image=$2; shift 2 ;;
    --compose-dir) [ $# -ge 2 ] || usage; compose_dir=$2; shift 2 ;;
    -h | --help) usage ;;
    -*) printf 'option inconnue : %s\n' "$1" >&2; usage ;;
    *) [ -z "$backup" ] || usage; backup=$1; shift ;;
  esac
done
[ -n "$backup" ] || usage
case $max_age_days in
  '' | *[!0-9]*) die "$EXIT_USAGE" "--age-max attend un nombre de jours" ;;
esac
[ -z "$confirmed_images" ] || [ "$unsigned_ok" -eq 1 ] \
  || die "$EXIT_USAGE" "--confirmer-images va avec --sans-signature"
[ "$trial" -eq 0 ] || [ "$material_only" -eq 1 ] || die "$EXIT_USAGE" "--essai va avec --materiel-seul"
[ -n "$keys_identity" ] || keys_identity=$identity
[ -n "$keys_identity" ] || die "$EXIT_USAGE" "--identite manquant"
[ "$material_only" -eq 1 ] || [ -n "$identity" ] || die "$EXIT_USAGE" "--identite manquant"
[ -n "$signing_pub" ] || [ "$unsigned_ok" -eq 1 ] || die "$EXIT_USAGE" "--cle-publique-signature \
manquant (clé publique de confiance de la signature des sauvegardes ; --sans-signature pour s'en passer)"

require_tool openssl
require_tool age "https://age-encryption.org"
require_tool tar
[ -z "$signing_pub" ] || require_tool ssh-keygen "paquet openssh-client"
require_tool "$DOCKER"

to_abs() { (cd "$(dirname "$1")" && printf '%s/%s\n' "$(pwd)" "${1##*/}"); }
[ -d "$backup" ] || die "$EXIT_PREREQ" "sauvegarde introuvable : $backup"
backup=$(cd "$backup" && pwd)
check_identity_file "$keys_identity"
keys_identity=$(to_abs "$keys_identity")
if [ -n "$identity" ]; then
  check_identity_file "$identity"
  identity=$(to_abs "$identity")
fi
manifest="$backup/$MANIFEST"

[ -d "$compose_dir" ] || die "$EXIT_PREREQ" "répertoire compose introuvable : $compose_dir"
cd "$compose_dir"
compose_dir=$(pwd)
TOOLS_IMAGE=$(tools_image)
[ -n "$TOOLS_IMAGE" ] || die "$EXIT_PREREQ" "image outil introuvable (RMM_BACKUP_TOOLS_IMAGE)"
umask 077

# --- 1. Contrôle complet de la sauvegarde avant de toucher à quoi que ce soit ------------------------
log "1. contrôle de la sauvegarde $backup"
if [ -n "$signing_pub" ]; then
  verify_signature "$backup" "$signing_pub"
else
  warn "--sans-signature : provenance de la sauvegarde NON vérifiée (un dépôt compromis peut avoir \
remplacé la configuration ou la base). Vérifier les images affichées avant de laisser la pile démarrer."
fi
verify_manifest "$backup"
expected_fp=$(manifest_get "$manifest" certificat_agents_sha256)
expected_key=$(manifest_get "$manifest" cle_identite_sha256)
cert_source=$(manifest_get "$manifest" certificat_agents_source)
backup_format=$(manifest_get "$manifest" format)
check_keys_archive "$keys_identity" "$backup/$KEYS_FILE" "$manifest"
identity_members=$(keys_archive_identity_members "$keys_identity" "$backup/$KEYS_FILE") \
  || die "$EXIT_INTEGRITY" "$KEYS_FILE : archive tar illisible"
if [ "$material_only" -eq 0 ]; then
  check_dump "$identity" "$backup/$DUMP_FILE"
  check_env "$identity" "$backup/$ENV_FILE"
  if [ "$backup_format" = "$BACKUP_FORMAT" ]; then
    check_packages_archive "$identity" "$backup/$PACKAGES_FILE" "$manifest"
  fi
fi
created=$(manifest_get "$manifest" cree_le)
log "  sauvegarde du $created : déchiffrable et conforme"
# Fraîcheur (issue #35). La signature prouve l'origine, pas que c'est la DERNIÈRE sauvegarde : une
# ancienne, glissée dans un répertoire au nom récent, ramènerait un état révoqué depuis.
created_epoch=$(utc_epoch "$created")
[ -n "$created_epoch" ] || die "$EXIT_INTEGRITY" "manifeste : cree_le illisible (« $created »)"
backup_name=${backup##*/}
name_epoch=$(utc_epoch "${backup_name#rmm-}")
if [ "$backup_name" != "rmm-${backup_name#rmm-}" ] || [ -z "$name_epoch" ]; then
  warn "répertoire « $backup_name » renommé : sa date n'est pas comparable à celle du manifeste \
($created). Vérifier que c'est bien la sauvegarde voulue."
elif [ "$created_epoch" -lt "$name_epoch" ] || [ $((created_epoch - name_epoch)) -gt 86400 ]; then
  # sauvegarder.sh nomme le répertoire au début, et date le manifeste à la fin (quelques minutes).
  die "$EXIT_INTEGRITY" "le répertoire $backup_name ne correspond pas à la date signée du manifeste \
($created) : sauvegarde déplacée ou substituée"
fi
if [ "$material_only" -eq 0 ]; then
  now_epoch=$(date -u +%s)
  age_days=$(( (now_epoch - created_epoch) / 86400 ))
  if [ "$age_days" -gt "$max_age_days" ]; then
    die "$EXIT_REFUSED" "sauvegarde vieille de $age_days jour(s) (du $created), au-delà de --age-max \
$max_age_days : elle ramènerait les membres, machines et jetons révoqués depuis. Si c'est voulu \
(aucune sauvegarde plus récente), relancer avec --age-max $age_days."
  fi
fi
log "  empreinte attendue du certificat agents : $expected_fp"
if [ "$cert_source" = fourni ]; then
  warn "certificat agents FOURNI (RMM_AGENT_TLS_CERT) : le remettre en place vous-même avant le démarrage"
fi

# Matériel présent dans un volume : identique au manifeste ?
material_matches() {
  _found=$(volume_material "$1") || return 1
  [ "${_found% *}" = "$expected_key" ] || return 1
  [ "$cert_source" = fourni ] || [ "${_found#* }" = "$expected_fp" ]
}

# Restaure le matériel dans un volume vide (ou constate qu'il y est déjà, identique). Refuse un volume
# qui contient un AUTRE matériel : ce serait l'identité d'une autre instance, ou une identité générée
# par un démarrage prématuré de rmm-server.
restore_material() {
  _volume=$1
  if [ -z "$(volume_entries "$_volume")" ]; then
    echo 1 > "$status_file"
    # Fichiers d'identité seuls : les paquets d'une sauvegarde au format 1 n'y vont pas.
    if ! { age_decrypt "$keys_identity" "$backup/$KEYS_FILE"; echo $? > "$status_file"; } \
      | tools_sh "$_volume" rw "tar -C /data -xf - $identity_members \
          && chown -R 65532:65532 /data && chmod 700 /data \
          && find /data -mindepth 1 -type f -exec chmod 600 {} +"; then
      die "$EXIT_ERROR" "écriture du matériel dans $_volume en échec"
    fi
    [ "$(cat "$status_file")" = 0 ] || die "$EXIT_ERROR" "déchiffrement du matériel en échec"
    log "  matériel cryptographique écrit dans $_volume (0600, propriétaire 65532)"
  elif material_matches "$_volume"; then
    log "  $_volume contient déjà ce matériel, identique : laissé tel quel"
  else
    die "$EXIT_REFUSED" "$_volume contient un AUTRE matériel cryptographique (autre instance, ou \
rmm-server démarré avant la restauration). Rien n'est écrasé : vérifier, sauvegarder ce volume à \
part si besoin, puis : docker compose down (SANS -v), docker volume rm $_volume, rm .env (s'il vient \
de cette restauration), et relancer."
  fi
  material_matches "$_volume" \
    || die "$EXIT_INTEGRITY" "le matériel relu dans $_volume ne correspond pas au manifeste"
  log "  relu dans le volume : clé d'identité et certificat conformes au manifeste"
}

# Restaure le dépôt de paquets dans le volume packages-data : archive paquets.tar.age (format 2), ou
# paquets de l'archive du matériel (format 1, sous packages/sha256/). Le dépôt est adressé par contenu :
# extraire dans un volume qui a déjà des fichiers ne remplace un fichier que par le même contenu. Puis
# droits du service, et chaque fichier comparé à son empreinte dans le volume.
restore_packages() {
  _volume=$1
  echo 1 > "$status_file"
  if [ "$backup_format" = "$BACKUP_FORMAT" ]; then
    _expected=$(manifest_get "$manifest" paquets_nombre)
    _found=$({ age_decrypt "$identity" "$backup/$PACKAGES_FILE"; echo $? > "$status_file"; } \
      | tools_sh "$_volume" rw "tar -C /data -xf - && $PACKAGES_FIX_AND_CHECK") \
      || die "$EXIT_INTEGRITY" "écriture ou contrôle du dépôt de paquets dans $_volume en échec"
  elif keys_archive_has_packages "$keys_identity" "$backup/$KEYS_FILE"; then
    _expected=1
    _found=$({ age_decrypt "$keys_identity" "$backup/$KEYS_FILE"; echo $? > "$status_file"; } \
      | tools_sh "$_volume" rw "tar -C /data -xf - --strip-components=1 \
          $LEGACY_PACKAGES_DIR/$PACKAGES_OBJECTS && $PACKAGES_FIX_AND_CHECK") \
      || die "$EXIT_INTEGRITY" "écriture ou contrôle du dépôt de paquets dans $_volume en échec"
    log "  format 1 : paquets repris de $KEYS_FILE ($LEGACY_PACKAGES_DIR/), sans tmp/"
  else
    log "  aucun paquet dans cette sauvegarde (format 1)"
    return 0
  fi
  [ "$(cat "$status_file")" = 0 ] || die "$EXIT_ERROR" "déchiffrement du dépôt de paquets en échec"
  case $_found in
    '' | *[!0-9]*) die "$EXIT_INTEGRITY" "contrôle du dépôt de paquets illisible" ;;
  esac
  [ "$_found" -ge "$_expected" ] \
    || die "$EXIT_INTEGRITY" "$_found paquet(s) relus dans $_volume, $_expected attendus"
  log "  dépôt de paquets → $_volume : $_found fichier(s), chacun conforme à son empreinte"
}

status_file=$(mktemp "${TMPDIR:-/tmp}/rmm-restauration.XXXXXX")
trial_volume=""
env_written=0
# shellcheck disable=SC2329 # appelée par trap
cleanup() {
  rm -f "$status_file" "$compose_dir/.env.restauration" "$compose_dir/.env.restauration.n"
  if [ -n "$trial_volume" ]; then
    "$DOCKER" volume rm -f "$trial_volume" > /dev/null 2>&1 \
      || warn "volume d'essai $trial_volume à supprimer à la main (il contient des clés)"
  fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM

# --- Essai isolé du matériel (B2 : restauration testée indépendamment) --------------------------------
if [ "$trial" -eq 1 ]; then
  if [ -n "$server_image" ]; then
    # Image demandée (option ou RMM_SERVER_IMAGE) : elle seule.
    "$DOCKER" image inspect "$server_image" > /dev/null 2>&1 \
      || die "$EXIT_PREREQ" "image $server_image absente (docker load, ou autre --image-serveur)"
  else
    # Défaut : l'image rmm-server de la pile sauvegardée, lue dans le manifeste (signé, sauf
    # --sans-signature) : sa référence, puis son identifiant (même image chargée sous une autre
    # étiquette) ; à défaut, celle du .env, puis rmm-server:local. La première présente est prise.
    manifest_ref=$(manifest_server_image "$manifest" ref)
    manifest_id=$(manifest_server_image "$manifest" id)
    env_image=""
    [ ! -f .env ] || env_image=$(sed -n 's/^RMM_SERVER_IMAGE=//p' .env | head -n 1)
    tried=""
    for candidate in "$manifest_ref" "$manifest_id" "$env_image" rmm-server:local; do
      [ -n "$candidate" ] || continue
      tried="$tried $candidate"
      if "$DOCKER" image inspect "$candidate" > /dev/null 2>&1; then
        server_image=$candidate
        break
      fi
    done
    if [ -z "$server_image" ]; then
      if [ -n "$manifest_ref" ]; then
        die "$EXIT_PREREQ" "image rmm-server de la sauvegarde absente de cet hôte : $manifest_ref \
($manifest_id). La charger (docker load de l'archive de cette version), ou donner \
--image-serveur. Essayées :$tried"
      fi
      die "$EXIT_PREREQ" "le manifeste n'inscrit aucune image rmm-server (rmm-server arrêté lors de la \
sauvegarde ?) et aucune image n'est présente (essayées :$tried) : donner --image-serveur"
    fi
    log "  image de l'essai : $server_image"
  fi
  trial_volume="rmm-essai-materiel-$(date -u +%Y%m%dT%H%M%SZ)"
  log "2. essai isolé dans le volume jetable $trial_volume"
  "$DOCKER" volume create "$trial_volume" > /dev/null || die "$EXIT_ERROR" "docker volume create"
  restore_material "$trial_volume"
  if [ "$cert_source" = volume ]; then
    served=$("$DOCKER" run --rm --network none -v "$trial_volume:/var/lib/rmm-server" \
      "$server_image" cert-fingerprint 2>/dev/null | tr -d '\r' | tail -n 1) || served=""
    [ "$served" = "$expected_fp" ] \
      || die "$EXIT_INTEGRITY" "rmm-server ($server_image) lit l'empreinte « $served », attendu $expected_fp"
    log "  rmm-server ($server_image) lit ce matériel : empreinte $served, conforme"
    material_matches "$trial_volume" \
      || die "$EXIT_INTEGRITY" "rmm-server a modifié le matériel restauré (il en a généré un autre)"
  fi
  log "essai réussi : le matériel cryptographique de cette sauvegarde se restaure. Volume d'essai supprimé."
  exit "$EXIT_OK"
fi

project=$(compose_project)
[ -n "$project" ] || die "$EXIT_PREREQ" "nom du projet compose illisible (docker compose config)"

# --- Matériel seul, dans la pile ----------------------------------------------------------------------
if [ "$material_only" -eq 1 ]; then
  [ -f .env ] || die "$EXIT_PREREQ" "$compose_dir/.env absent (restaurer d'abord la configuration)"
  [ -z "$(dc ps --status running -q rmm-server)" ] \
    || die "$EXIT_REFUSED" "rmm-server tourne : l'arrêter d'abord (docker compose stop rmm-server)"
  volume=$(compose_volume "$project" server-data)
  [ -n "$volume" ] || die "$EXIT_PREREQ" "volume server-data absent : lancer « docker compose create »"
  log "2. matériel cryptographique → $volume"
  restore_material "$volume"
  log "matériel restauré. Démarrer : docker compose up -d, puis vérifier :"
  log "  docker compose exec rmm-server /usr/local/bin/rmm-server cert-fingerprint   # = $expected_fp"
  exit "$EXIT_OK"
fi

# --- Restauration complète ----------------------------------------------------------------------------
# 2. Configuration. Une pile vierge n'a pas de .env : on n'en écrase jamais un.
log "2. configuration (.env)"
[ ! -e .env ] || die "$EXIT_REFUSED" "$compose_dir/.env existe : pile non vierge. Le déplacer \
(mv .env .env.avant-restauration) si c'est voulu, puis relancer."
age_decrypt "$identity" "$backup/$ENV_FILE" > .env.restauration \
  || die "$EXIT_ERROR" "déchiffrement de .env en échec"
chmod 600 .env.restauration
log "  images que désigne la configuration (le reste vient de docker-compose.yml) :"
images=$(env_images .env.restauration)
if [ -n "$images" ]; then
  printf '%s\n' "$images" | sed 's/^/    /'
else
  log "    (aucune variable *IMAGE* : images par défaut de docker-compose.yml)"
fi
# Sans signature, la configuration n'est pas authentifiée : rien ne démarre tant que l'exploitant n'a
# pas vérifié CES images et recopié leur empreinte (issue #34). Rien n'est encore écrit : pile vierge.
if [ "$unsigned_ok" -eq 1 ]; then
  digest=$(images_digest "$images")
  if [ "$confirmed_images" != "$digest" ]; then
    [ -z "$confirmed_images" ] || warn "--confirmer-images $confirmed_images ne correspond pas à ces images"
    die "$EXIT_REFUSED" "--sans-signature : vérifier les images ci-dessus (origine, version, empreinte), \
puis relancer la même commande avec --confirmer-images $digest. Rien n'a été écrit."
  fi
  log "  images confirmées par l'exploitant (empreinte $digest)"
fi
# Configuration antérieure aux rôles rmm_server et rmm_console_data (issue #22) : leur mot de passe est
# ajouté, sinon docker compose refuserait de créer la pile. Le service db-roles crée les rôles au
# démarrage.
for name in RMM_DB_SERVER_PASSWORD RMM_DB_CONSOLE_DATA_PASSWORD; do
  if ! grep -q "^$name=." .env.restauration; then
    { grep -v "^$name=" .env.restauration || true; } > .env.restauration.n
    printf '%s=%s\n' "$name" "$(openssl rand -hex 32)" >> .env.restauration.n
    mv .env.restauration.n .env.restauration
    log "  $name absent (sauvegarde antérieure à son rôle PostgreSQL) : généré"
  fi
done
mv .env.restauration .env
env_written=1
log "  $compose_dir/.env restauré (0600)"
# Dossier monté par la CLI de secours (console-admin : liste d'IP d'une organisation, nouvel
# administrateur). Compose refuse de le créer : absent, la CLI ne démarre pas (issue #79). Vide : son
# contenu n'est pas sauvegardé.
if [ ! -d amorcage ]; then
  mkdir -m 700 amorcage || die "$EXIT_ERROR" "création de $compose_dir/amorcage"
  log "  $compose_dir/amorcage créé, vide (0700) : la CLI console-admin en a besoin"
fi

# 3. Aucun conteneur du projet ne doit exister : rmm-server n'a jamais démarré sur cette pile.
log "3. pile vierge ? (projet $project)"
if [ -n "$(dc ps -a -q 2>/dev/null)" ]; then
  [ "$env_written" -eq 0 ] || rm -f .env
  die "$EXIT_REFUSED" "des conteneurs du projet $project existent : pile non vierge (docker compose \
down d'abord ; garder le volume server-data s'il porte l'identité à conserver)"
fi
log "  création des volumes et conteneurs, sans démarrage (docker compose create)"
dc create > /dev/null || die "$EXIT_ERROR" "docker compose create en échec (images chargées ?)"
volume=$(compose_volume "$project" server-data)
[ -n "$volume" ] || die "$EXIT_PREREQ" "volume server-data du projet $project introuvable"

# 4. Matériel cryptographique, AVANT tout démarrage de rmm-server (identity.rs : un volume sans
#    graine ni certificat ferait générer une NOUVELLE identité, refusée par tous les agents).
log "4. matériel cryptographique → $volume"
restore_material "$volume"

# 4 bis. Dépôt de paquets, lui aussi avant tout démarrage : une version dont le fichier manque ne peut
#        plus être servie.
packages_volume=$(compose_volume "$project" packages-data)
[ -n "$packages_volume" ] || die "$EXIT_PREREQ" "volume packages-data du projet $project introuvable \
(docker-compose.yml antérieur au dépôt de paquets séparé ?)"
log "4 bis. dépôt de paquets → $packages_volume"
restore_packages "$packages_volume"

# 5. Base : démarrée seule, vérifiée vide, remplie.
#    Le vidage peut porter du code posé par un rmm-server compromis avant la sauvegarde (vue, fonction,
#    contrainte, déclencheur, index sur expression) : il s'exécute avec les droits de la session qui
#    touche l'objet. AUCUNE session superutilisateur ne touche donc un objet restauré (issue #301) :
#    `postgres` ne lit que le catalogue, avant la restauration ; ensuite, vraies connexions des rôles
#    applicatifs, par la socket locale du conteneur (sans mot de passe). Une session `postgres` passée en
#    `rmm` (SET ROLE, `pg_restore --role`) ne suffit pas : le code appelé en sort par RESET ROLE.
#    `rmm` possède aussi les comptes (schéma `auth`) : le schéma `rmm`, que rmm-server écrit, n'est donc pas
#    restauré par lui mais par `rmm_server`, sans aucun droit sur `auth`, et AVANT que `auth` existe (issue
#    #368). Séquence rejouée sur un vrai PostgreSQL par deploy/compose/postgres/test-roles.sh.
#    search_path figé partout (issue #149) : aucun nom ne se résout dans un schéma restauré.
pg_session_env='PGOPTIONS=-c search_path=pg_catalog,pg_temp'
log "5. base PostgreSQL"
dc up -d --wait db > /dev/null || die "$EXIT_ERROR" "démarrage de db en échec"
tables=$(dc exec -T --env "$pg_session_env" db psql --username=postgres --dbname=rmm -Atc \
  "select count(*) from pg_tables where schemaname in ('public', 'rmm', 'auth')" | tr -d '\r') \
  || die "$EXIT_ERROR" "lecture de la base en échec"
[ "$tables" = 0 ] || die "$EXIT_REFUSED" "la base rmm contient déjà $tables table(s) : volume db-data \
non vierge. Rien n'est écrasé (docker compose down, docker volume rm ${project}_db-data, puis relancer)."
retry_hint="Pour relancer : docker compose down (SANS -v), docker volume rm ${project}_db-data, rm .env"
# pg_restore_dump OPTION… : vidage déchiffré, passé par tube à pg_restore. pg_restore s'arrête dès qu'il a lu
# le dernier objet demandé : le reste (les données de `rmm` suivent celles de `auth` et `public`) est vidé dans
# le conteneur, sinon age, interrompu, ferait passer une sauvegarde saine pour un déchiffrement en échec.
pg_restore_dump() {
  echo 1 > "$status_file"
  # shellcheck disable=SC2016 # développé par le shell du conteneur
  { age_decrypt "$identity" "$backup/$DUMP_FILE"; echo $? > "$status_file"; } \
    | dc exec -T --env "$pg_session_env" db sh -c 'pg_restore "$@"; rc=$?; cat > /dev/null; exit "$rc"' \
      pg_restore "$@"
}
decrypted() { [ "$(cat "$status_file")" = 0 ]; }
# Sommaire du vidage, lu sans rien exécuter. Dans `public` et `auth`, l'instance n'a jamais eu que des tables
# (celles de la console, ADR 0013) : une fonction SECURITY DEFINER laissée là rouvrirait `auth` à rmm-server
# pour de bon, roles.sql ne la retirerait pas. Une ligne : « id; oid oid TYPE schéma nom ».
toc=$(pg_restore_dump --list) || die "$EXIT_ERROR" "sommaire du vidage illisible (pg_restore --list)"
decrypted || die "$EXIT_ERROR" "déchiffrement du vidage en échec"
toc=$(printf '%s\n' "$toc" | tr -cd '[:print:]\n')
toc_id='^[0-9]+; [0-9]+ [0-9]+'
printf '%s\n' "$toc" | grep -qE "$toc_id" || die "$EXIT_ERROR" "sommaire du vidage vide"
account_code=$(printf '%s\n' "$toc" | grep -E "$toc_id [A-Z][A-Z ]* (public|auth) " | grep -vE "$toc_id \
(TABLE|TABLE DATA|SEQUENCE|SEQUENCE OWNED BY|SEQUENCE SET|DEFAULT|CONSTRAINT|FK CONSTRAINT|INDEX|COMMENT|ACL) (public|auth) " \
  || true)
if [ -n "$account_code" ]; then
  printf '%s\n' "$account_code" | sed 's/^/    /' >&2
  die "$EXIT_REFUSED" "le vidage porte dans les schémas public ou auth les objets ci-dessus, que l'instance ne crée \
jamais : sauvegarde peut-être piégée. La base est restée vide. Prendre une sauvegarde antérieure, ou \
relire celle-ci (docs/exploitation/sauvegarde.md § 5, « Contenu du vidage »). $retry_hint"
fi
other_schemas=$(printf '%s\n' "$toc" | sed -nE "s/$toc_id SCHEMA - (.*) [^ ]+\$/\1/p" \
  | grep -vxE 'rmm|auth|public' || true)
[ -z "$other_schemas" ] || warn "schéma(s) étranger(s) à l'instance, NON restauré(s) : \
$(printf '%s' "$other_schemas" | tr '\n' ' ')"

# Rôles et schéma `rmm` (à rmm_data) posés sur la base encore vide, par le service qui les repasse à chaque
# démarrage : rmm_server existe avant la restauration, et n'a aucun droit sur `public` ni sur la base.
dc run --rm --no-deps -T db-roles < /dev/null > /dev/null || die "$EXIT_ERROR" "création des rôles en échec (db-roles)"

# restore_schemas ROLE OPTION… : une transaction, connectée en ROLE. `--schema` ne crée pas le schéma.
restore_schemas() {
  _role=$1
  shift
  pg_restore_dump "--username=$_role" --dbname=rmm --no-owner --no-privileges --exit-on-error \
    --single-transaction "$@" \
    || die "$EXIT_ERROR" "pg_restore ($*) en échec, transaction annulée : base incomplète. $retry_hint"
  decrypted || die "$EXIT_ERROR" "déchiffrement du vidage en échec : base incomplète. $retry_hint"
}
restore_schemas rmm_server --schema=rmm
# Le code qui vient de s'exécuter a pu ouvrir le schéma `rmm` : refermé, pour qu'aucune contrainte ni valeur par
# défaut de `auth` ou `public` n'en appelle une fonction en `rmm`. db-roles le refait à chaque démarrage.
dc exec -T --env "$pg_session_env" db psql --username=rmm_server --dbname=rmm -v ON_ERROR_STOP=1 -Atqc \
  "revoke all on schema rmm from public, rmm" > /dev/null \
  || die "$EXIT_ERROR" "fermeture du schéma rmm en échec. $retry_hint"
if printf '%s\n' "$toc" | grep -qE "$toc_id SCHEMA - auth "; then
  dc exec -T --env "$pg_session_env" db psql --username=rmm --dbname=rmm -v ON_ERROR_STOP=1 -Atqc \
    "create schema auth" > /dev/null || die "$EXIT_ERROR" "création du schéma auth en échec. $retry_hint"
fi
restore_schemas rmm --schema=auth --schema=public
log "  base restaurée"
# Sessions de la console purgées (issue #35) : une session volée avant la sauvegarde, ou ouverte depuis
# par un membre retiré, ne doit pas revivre avec la base restaurée. Chacun se reconnecte. Session du rôle
# `rmm`, à qui la restauration vient de donner la table.
dc exec -T --env "$pg_session_env" db psql --username=rmm --dbname=rmm -v ON_ERROR_STOP=1 -Atc \
  "do \$\$ begin if to_regclass('auth.session') is not null then delete from auth.session; end if; end \$\$" \
  > /dev/null || die "$EXIT_ERROR" "purge des sessions de la console en échec"
log "  sessions de la console purgées : chacun se reconnecte"

# 6. Démarrage de toute la pile, puis contrôle de l'empreinte servie.
log "6. démarrage de la pile"
dc up -d > /dev/null || die "$EXIT_ERROR" "docker compose up en échec"
server_id=$(dc ps -q rmm-server)
[ -n "$server_id" ] || die "$EXIT_ERROR" "conteneur rmm-server introuvable"
stable=0
tries=0
while [ "$stable" -lt 3 ]; do
  tries=$((tries + 1))
  [ "$tries" -le 60 ] || die "$EXIT_ERROR" "rmm-server ne reste pas démarré (docker compose logs rmm-server)"
  state=$("$DOCKER" inspect -f '{{.State.Status}} {{.RestartCount}}' "$server_id")
  if [ "$state" = "running 0" ]; then
    stable=$((stable + 1))
  else
    stable=0
    case $state in
      exited* | dead* | "running "[1-9]* | restarting*)
        dc logs --tail 30 rmm-server >&2 || true
        die "$EXIT_ERROR" "rmm-server s'est arrêté ($state)" ;;
    esac
  fi
  sleep 2
done

# Machines comptées par `rmm_server`, qui n'a aucun droit sur le schéma `auth`. Information seulement : un
# échec n'arrête rien.
machines=$(dc exec -T --env "$pg_session_env" db psql --username=rmm_server --dbname=rmm -Atc \
  "select count(*) from rmm.machines") || machines="?"
log "  $(printf '%s' "$machines" | tr -d '\r') machine(s) inscrite(s) dans la base restaurée"

log "7. empreinte du certificat agents servie par rmm-server"
served=$(dc exec -T rmm-server /usr/local/bin/rmm-server cert-fingerprint 2>/dev/null \
  | tr -d '\r' | tail -n 1) || served=""
if [ "$served" != "$expected_fp" ]; then
  die "$EXIT_INTEGRITY" "rmm-server sert l'empreinte « $served », la sauvegarde $expected_fp : \
LE PARC NE SE RECONNECTERA PAS. Arrêter la pile (docker compose stop) et ne rien enrôler."
fi
log "  $served : identique au manifeste, les agents reconnaîtront ce serveur"

cat <<EOF

Restauration terminée. Reste à faire, dans cet ordre :
  1. AVANT le DNS des agents : vérifier que l'ancien serveur est arrêté et le restera. L'instance est
     revenue à la date de la sauvegarde : ce qui a été retiré ou révoqué depuis est à refaire.
     Si agents.<domaine> ne mène pas encore à ce serveur (deux enregistrements DNS distincts) :
       - dans .env, noter RMM_CONSOLE_ALLOWED_CIDRS et RMM_MCP_RESOURCE, mettre dans la première la
         seule adresse du poste d'administration, vider la seconde, puis : docker compose up -d
       - faire pointer console.<domaine> seul vers CE serveur (ports 80 et 443 ouverts).
     S'il y mène déjà, les machines se reconnectent dès maintenant. Sur un retour arrière, filtrer les
     ports 80 et 443 sur le pare-feu placé devant le serveur ; sur un serveur neuf, voir le guide.
     Guide : docs/exploitation/sauvegarde.md, § 5 étape 4 et § 8 « Retour arrière ».
  2. Se connecter à la console avec un compte existant (comptes, organisations et jetons restaurés ; une
     page de connexion restée ouverte peut demander de se connecter deux fois), puis refaire, d'après votre
     registre d'exploitation : membres, machines désactivées, jetons d'enrôlement, accès des agents d'IA,
     clés de jetons (docs/exploitation/cles-de-jetons.md).
  3. Ensuite seulement, ouvrir le service : remettre les valeurs notées dans .env (docker compose up -d),
     lever le filtrage, faire pointer agents.<domaine> vers CE serveur.
  4. Suivre le retour du parc (reconnexion seule, repli plafonné à 30 s ; P6 : moins de 5 min) :
       docker compose exec -e PGOPTIONS="-c search_path=pg_catalog" db psql -U rmm_server -d rmm -Atc \\
         "select status, count(*) from rmm.machines group by status"
  5. Vérifier le contenu de amorcage/ : il n'est pas sauvegardé. Le script le crée vide s'il est absent
     et le laisse tel quel s'il existe déjà (fichier d'amorçage ou jetons antérieurs possibles).
  6. Retirer la clé privée age de ce serveur (elle ne doit pas y rester), puis reprendre les
     sauvegardes planifiées (sauvegarder.sh) sur ce serveur.
EOF
exit "$EXIT_OK"
