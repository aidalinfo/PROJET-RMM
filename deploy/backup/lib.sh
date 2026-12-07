# shellcheck shell=sh
# Constantes utilisées par les scripts qui sourcent ce fichier :
# shellcheck disable=SC2034
# Fonctions communes de sauvegarder.sh, verifier.sh et restaurer.sh (CDC §7.4, B1 à B4).
# Sourcé, jamais exécuté. POSIX sh : fonctionne avec dash (Debian) et le sh de macOS.
#
# Outils de l'hôte : openssl (empreintes, partout), age (chiffrement), ssh-keygen (signature du
# manifeste, OpenSSH 8.1 ou plus récent), tar, docker (sauvegarde et restauration seulement). Aucun
# contenu de clé ni de .env n'est jamais affiché : seules des empreintes SHA-256 sortent, et une clé
# privée age ne passe que par des tubes, jamais par un fichier en clair de l'hôte.

# Codes de sortie, communs aux trois scripts (documentés dans docs/exploitation/sauvegarde.md).
EXIT_OK=0
EXIT_ERROR=1        # échec d'une étape (docker, pg_dump, age…)
EXIT_USAGE=2        # option inconnue ou manquante
EXIT_PREREQ=3       # outil, fichier, conteneur ou volume manquant
EXIT_INTEGRITY=4    # manifeste, empreinte de fichier, déchiffrement ou empreinte du certificat
EXIT_REFUSED=5      # refus de sécurité : pile non vierge, clé privée sur le serveur, matériel différent

# Format 2 : dépôt de paquets dans sa propre archive (paquets.tar.age), matériel réduit aux fichiers
# d'identité. Le format 1 (paquets, s'il y en avait, DANS l'archive du matériel) reste lisible et
# restaurable : ses paquets sont alors remis dans le volume du dépôt.
BACKUP_FORMAT="rmm-sauvegarde/2"
BACKUP_FORMAT_V1="rmm-sauvegarde/1"
MANIFEST="manifeste.txt"
SIGNATURE_FILE="manifeste.txt.sig"
# Espace de noms et identité de la signature SSH (ssh-keygen -Y) : une signature faite pour un autre
# usage de la même clé n'est pas acceptée ici.
SIGNATURE_NAMESPACE="rmm-sauvegarde"
SIGNER_IDENTITY="rmm-sauvegarde"
DUMP_FILE="base.dump.age"
KEYS_FILE="materiel-crypto.tar.age"
ENV_FILE="configuration.env.age"
PACKAGES_FILE="paquets.tar.age"
SERVER_KEY="server-identity.key"
TLS_CERT="agent-tls.crt"
TLS_KEY="agent-tls.key"
# Seuls fichiers de l'archive du matériel (format 2) : rien d'autre de RMM_DATA_DIR n'y entre.
IDENTITY_FILES="$SERVER_KEY $TLS_CERT $TLS_KEY"
# Dépôt de paquets : fichiers de contenu sous sha256/<empreinte> ; tmp/ (envois en cours) n'est jamais
# sauvegardé. Ancienne disposition (avant le volume packages-data) : sous packages/ du volume du serveur.
PACKAGES_OBJECTS="sha256"
LEGACY_PACKAGES_DIR="packages"

DOCKER=${RMM_DOCKER:-docker}

log() { printf '%s\n' "$*"; }
warn() { printf 'attention : %s\n' "$*" >&2; }
die() {
  code=$1
  shift
  printf 'erreur : %s\n' "$*" >&2
  exit "$code"
}

require_tool() {
  command -v "$1" >/dev/null 2>&1 || die "$EXIT_PREREQ" "outil introuvable : $1${2:+ ($2)}"
}

# SHA-256 en hexadécimal minuscule de l'entrée standard (openssl : présent sur Linux et macOS).
sha256_stdin() {
  openssl dgst -sha256 -r | sed 's/[[:space:]].*$//' | tr 'A-F' 'a-f'
}

sha256_file() {
  [ -f "$1" ] || return 1
  sha256_stdin < "$1"
}

# Empreinte SHA-256 du certificat (feuille, DER) lu en PEM sur l'entrée standard : la valeur que les
# agents épinglent (rmm_protocol::handshake::certificate_fingerprint, SHA-256 du DER).
cert_fingerprint_stdin() {
  _der=$(mktemp "${TMPDIR:-/tmp}/rmm-cert.XXXXXX") || return 1
  if ! openssl x509 -outform DER > "$_der" 2>/dev/null || [ ! -s "$_der" ]; then
    rm -f "$_der"
    return 1
  fi
  sha256_file "$_der"
  rm -f "$_der"
}

is_sha256() {
  case $1 in
    *[!0-9a-f]*) return 1 ;;
  esac
  [ ${#1} -eq 64 ]
}

utc_now() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# --- Manifeste ----------------------------------------------------------------------------------------
# Texte, une entrée `clé=valeur` par ligne, sans secret :
#   format=rmm-sauvegarde/2
#   cree_le=2026-11-27T02:30:00Z
#   projet_compose=rmm
#   version_depot=<commit court>|inconnue              (inconnue : deploy/ n'est pas un clone git)
#   image=<service> <référence> <identifiant>          (une ligne par conteneur de la pile)
#   certificat_agents_source=volume|fourni
#   certificat_agents_sha256=<hex>                     (ce que les agents épinglent)
#   cle_identite_sha256=<hex>                          (SHA-256 de la graine : contrôle, pas la clé)
#   paquets_source=volume|donnees-serveur              (format 2 : volume packages-data, ou ancienne
#                                                       disposition sous packages/ de server-data)
#   paquets_nombre=<n>                                 (format 2 : fichiers du dépôt archivés)
#   fichier=<sha256> <nom>                             (une ligne par fichier chiffré)

manifest_get() {
  sed -n "s/^$2=//p" "$1" | head -n 1
}

# Image du service rmm-server inscrite au manifeste ($1) : référence ($2 = ref) ou identifiant
# ($2 = id), ou rien si le manifeste n'a pas de ligne `image=rmm-server …`.
manifest_server_image() {
  _line=$(sed -n 's/^image=rmm-server //p' "$1" | head -n 1)
  [ -n "$_line" ] || return 0
  case $2 in
    ref) printf '%s\n' "${_line%% *}" ;;
    id) printf '%s\n' "${_line#* }" ;;
  esac
}

# Lignes « <sha256> <nom> » des fichiers listés.
manifest_files() {
  sed -n 's/^fichier=//p' "$1"
}

# Écrit l'entrée `fichier=` d'un fichier du répertoire de sauvegarde.
manifest_add_file() {
  _hash=$(sha256_file "$1/$2") || return 1
  is_sha256 "$_hash" || return 1
  printf 'fichier=%s %s\n' "$_hash" "$2" >> "$1/$MANIFEST"
}

# Vérifie le manifeste et l'empreinte de chaque fichier, sans rien déchiffrer. Code EXIT_INTEGRITY
# (via die) au premier défaut ; sinon retour 0.
verify_manifest() {
  _dir=$1
  [ -d "$_dir" ] || die "$EXIT_PREREQ" "sauvegarde introuvable : $_dir"
  _m="$_dir/$MANIFEST"
  [ -f "$_m" ] || die "$EXIT_INTEGRITY" "$MANIFEST absent de $_dir"
  _format=$(manifest_get "$_m" format)
  case $_format in
    "$BACKUP_FORMAT" | "$BACKUP_FORMAT_V1") ;;
    *) die "$EXIT_INTEGRITY" "format de sauvegarde inconnu : « $_format » (attendu $BACKUP_FORMAT)" ;;
  esac
  [ -n "$(manifest_get "$_m" cree_le)" ] || die "$EXIT_INTEGRITY" "manifeste : cree_le manquant"
  _fp=$(manifest_get "$_m" certificat_agents_sha256)
  is_sha256 "$_fp" || die "$EXIT_INTEGRITY" "manifeste : certificat_agents_sha256 manquant ou invalide"
  _kh=$(manifest_get "$_m" cle_identite_sha256)
  is_sha256 "$_kh" || die "$EXIT_INTEGRITY" "manifeste : cle_identite_sha256 manquant ou invalide"
  case $(manifest_get "$_m" certificat_agents_source) in
    volume | fourni) ;;
    *) die "$EXIT_INTEGRITY" "manifeste : certificat_agents_source manquant ou invalide" ;;
  esac
  _required_files="$DUMP_FILE $KEYS_FILE $ENV_FILE"
  if [ "$_format" = "$BACKUP_FORMAT" ]; then
    _required_files="$_required_files $PACKAGES_FILE"
    case $(manifest_get "$_m" paquets_nombre) in
      '' | *[!0-9]*) die "$EXIT_INTEGRITY" "manifeste : paquets_nombre manquant ou invalide" ;;
    esac
    case $(manifest_get "$_m" paquets_source) in
      volume | donnees-serveur) ;;
      *) die "$EXIT_INTEGRITY" "manifeste : paquets_source manquant ou invalide" ;;
    esac
  else
    warn "sauvegarde au format 1 : les paquets éventuels sont dans $KEYS_FILE (remis dans le volume \
du dépôt à la restauration complète)"
  fi
  for _required in $_required_files; do
    manifest_files "$_m" | grep -q " $_required\$" \
      || die "$EXIT_INTEGRITY" "manifeste : $_required n'est pas listé"
  done
  _tmp_list=$(mktemp "${TMPDIR:-/tmp}/rmm-manifeste.XXXXXX") || die "$EXIT_ERROR" "mktemp"
  manifest_files "$_m" > "$_tmp_list"
  _bad=0
  while read -r _hash _name; do
    case $_name in
      "" | */* | .*) _bad=1; warn "manifeste : nom de fichier refusé : « $_name »"; continue ;;
    esac
    if ! is_sha256 "$_hash"; then
      _bad=1; warn "manifeste : empreinte invalide pour $_name"; continue
    fi
    if [ ! -f "$_dir/$_name" ]; then
      _bad=1; warn "fichier manquant : $_name"; continue
    fi
    _actual=$(sha256_file "$_dir/$_name")
    if [ "$_actual" != "$_hash" ]; then
      _bad=1; warn "empreinte différente : $_name (fichier altéré ou incomplet)"; continue
    fi
    log "  ok  $_name"
  done < "$_tmp_list"
  rm -f "$_tmp_list"
  [ "$_bad" -eq 0 ] || die "$EXIT_INTEGRITY" "sauvegarde $_dir : contrôle des empreintes en échec"
  for _f in "$_dir"/*; do
    [ -e "$_f" ] || continue
    _n=${_f##*/}
    [ "$_n" = "$MANIFEST" ] && continue
    [ "$_n" = "$SIGNATURE_FILE" ] && continue
    manifest_files "$_m" | grep -q " $_n\$" || warn "fichier non listé dans le manifeste, ignoré : $_n"
  done
  return 0
}

# --- Signature du manifeste (authenticité) ------------------------------------------------------------
# age chiffre vers des clés PUBLIQUES présentes sur le serveur : n'importe qui peut produire un fichier
# chiffré valide, et le manifeste en clair se recalcule. Seule la signature du manifeste, vérifiée avec
# une clé publique de confiance fournie par l'opérateur (JAMAIS lue dans la sauvegarde), prouve que la
# sauvegarde vient du serveur. La clé PRIVÉE de signature est sur le serveur (elle signe chaque nuit) :
# elle protège contre un dépôt hors site compromis, pas contre un serveur compromis.

# Clé privée OpenSSH de signature, sans phrase de passe (sauvegarde planifiée).
check_signing_key() {
  [ -f "$1" ] || die "$EXIT_PREREQ" "clé de signature introuvable : $1"
  [ -r "$1" ] || die "$EXIT_PREREQ" "clé de signature illisible : $1"
  grep -q 'BEGIN OPENSSH PRIVATE KEY' "$1" \
    || die "$EXIT_PREREQ" "$1 n'est pas une clé privée OpenSSH (ssh-keygen -t ed25519 -N '' -f …)"
}

# Signe le manifeste d'un répertoire de sauvegarde ($1) avec la clé privée $2 : $1/$SIGNATURE_FILE.
sign_manifest() {
  _err=$(ssh-keygen -Y sign -f "$2" -n "$SIGNATURE_NAMESPACE" "$1/$MANIFEST" 2>&1 < /dev/null) \
    || die "$EXIT_ERROR" "signature du manifeste en échec : $_err"
  [ -s "$1/$SIGNATURE_FILE" ] || die "$EXIT_ERROR" "signature du manifeste absente après ssh-keygen"
}

# Fichier allowed_signers (ssh-keygen -Y verify) construit depuis un fichier de clés PUBLIQUES SSH (une
# par ligne : plusieurs clés acceptées le temps d'un renouvellement). Écrit sur la sortie standard.
allowed_signers_from() {
  awk -v id="$SIGNER_IDENTITY" '$1 ~ /^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(256|384|521)|sk-ssh-ed25519@openssh\.com)$/ && NF >= 2 { print id, $1, $2 }' "$1"
}

# Vérifie la signature du manifeste de $1 avec la clé publique de confiance $2. Code EXIT_INTEGRITY si
# la signature est absente ou invalide.
verify_signature() {
  _dir=$1
  _pub=$2
  [ -f "$_pub" ] || die "$EXIT_PREREQ" "clé publique de signature introuvable : $_pub"
  if grep -q 'PRIVATE KEY' "$_pub"; then
    die "$EXIT_REFUSED" "$_pub contient une clé PRIVÉE : seule la clé publique (.pub) sert à vérifier"
  fi
  _pub_abs=$(cd "$(dirname "$_pub")" && pwd)
  _dir_abs=$(cd "$_dir" && pwd)
  case $_pub_abs/ in
    "$_dir_abs"/*) die "$EXIT_REFUSED" "la clé publique de signature est DANS la sauvegarde : elle doit \
venir d'ailleurs (copie de confiance gardée par l'opérateur)" ;;
  esac
  [ -f "$_dir/$SIGNATURE_FILE" ] || die "$EXIT_INTEGRITY" "$SIGNATURE_FILE absent : manifeste non \
signé, provenance invérifiable (voir --sans-signature dans docs/exploitation/sauvegarde.md)"
  _allowed=$(mktemp "${TMPDIR:-/tmp}/rmm-signataires.XXXXXX") || die "$EXIT_ERROR" "mktemp"
  allowed_signers_from "$_pub" > "$_allowed"
  if [ ! -s "$_allowed" ]; then
    rm -f "$_allowed"
    die "$EXIT_PREREQ" "$_pub : aucune clé publique SSH (ligne « ssh-ed25519 AAAA… »)"
  fi
  if ssh-keygen -Y verify -f "$_allowed" -I "$SIGNER_IDENTITY" -n "$SIGNATURE_NAMESPACE" \
    -s "$_dir/$SIGNATURE_FILE" < "$_dir/$MANIFEST" > /dev/null 2>&1; then
    rm -f "$_allowed"
    log "  signature du manifeste : valide (clé de confiance $_pub)"
    return 0
  fi
  rm -f "$_allowed"
  die "$EXIT_INTEGRITY" "signature du manifeste INVALIDE : manifeste modifié, ou signé par une autre \
clé que celle de confiance. Ne pas restaurer cette sauvegarde."
}

# --- Chiffrement (age) --------------------------------------------------------------------------------

# Un fichier de destinataires age ne doit contenir que des clés PUBLIQUES : une clé privée sur le
# serveur annulerait le chiffrement (B2).
check_recipients_file() {
  [ -f "$1" ] || die "$EXIT_PREREQ" "fichier de destinataires introuvable : $1"
  if grep -q 'AGE-SECRET-KEY-' "$1" || grep -q 'PRIVATE KEY' "$1"; then
    die "$EXIT_REFUSED" "$1 contient une clé PRIVÉE : seules les clés publiques (age1…) vont sur le serveur"
  fi
  grep -Eq '^(age1[0-9a-z]+|ssh-ed25519 |ssh-rsa )' "$1" \
    || die "$EXIT_PREREQ" "$1 : aucun destinataire age (ligne « age1… » ou clé SSH publique)"
}

check_identity_file() {
  [ -f "$1" ] || die "$EXIT_PREREQ" "fichier d'identité age introuvable : $1"
  [ -r "$1" ] || die "$EXIT_PREREQ" "fichier d'identité age illisible : $1"
}

# Déchiffre un fichier vers la sortie standard.
age_decrypt() {
  age --decrypt -i "$1" "$2"
}

# Déchiffrement complet d'essai : age authentifie chaque bloc, un succès prouve que le fichier n'a pas été
# altéré DEPUIS son chiffrement, pas qu'il vient du serveur (n'importe qui peut chiffrer vers une clé
# publique) : la provenance repose sur la signature du manifeste (verify_signature).
check_decrypts() {
  age_decrypt "$1" "$2" > /dev/null 2>&1 \
    || die "$EXIT_INTEGRITY" "déchiffrement impossible : ${2##*/} (mauvaise clé, ou fichier altéré)"
}

# Contrôle de la base chiffrée : déchiffrement complet, puis en-tête du format personnalisé.
check_dump() {
  check_decrypts "$1" "$2"
  _magic=$(age_decrypt "$1" "$2" 2>/dev/null | dd bs=1 count=5 2>/dev/null)
  [ "$_magic" = "PGDMP" ] || die "$EXIT_INTEGRITY" "${2##*/} n'est pas un vidage pg_dump --format=custom"
}

# Références d'image de la configuration ($1, en clair) : non secrètes, affichées avant tout démarrage
# pour que l'opérateur voie quelles images la pile restaurée va lancer.
env_images() {
  grep -E '^[A-Z0-9_]*IMAGE[A-Z0-9_]*=' "$1" || true
}

# Empreinte courte (16 caractères hexadécimaux) d'une liste d'images : à recopier par l'exploitant dans
# `restaurer.sh --confirmer-images` (issue #34), preuve qu'il a lu CETTE liste.
images_digest() {
  printf '%s\n' "$1" | openssl dgst -sha256 -r | cut -c1-16
}

# Secondes depuis l'époque d'une date `AAAA-MM-JJTHH:MM:SSZ` (manifeste) ou `AAAAMMJJTHHMMSSZ` (nom
# du répertoire) ; vide si illisible. Forme « AAAA-MM-JJ HH:MM:SS » : lue par date de GNU et de busybox.
utc_epoch() {
  _d=$(printf '%s' "$1" | sed -nE \
    -e 's/^([0-9]{4})-([0-9]{2})-([0-9]{2})T([0-9]{2}):([0-9]{2}):([0-9]{2})Z$/\1-\2-\3 \4:\5:\6/p' \
    -e 's/^([0-9]{4})([0-9]{2})([0-9]{2})T([0-9]{2})([0-9]{2})([0-9]{2})Z$/\1-\2-\3 \4:\5:\6/p')
  [ -n "$_d" ] || return 0
  date -u -d "$_d" +%s 2>/dev/null || true
}

# Contrôle de la configuration chiffrée, sans en afficher une valeur. Refuse une variable `COMPOSE_*` :
# docker compose la lit dans .env (fichier compose, nom du projet, profils…), ce qui ferait lancer
# autre chose que docker-compose.yml (issue #34).
check_env() {
  check_decrypts "$1" "$2"
  if age_decrypt "$1" "$2" 2>/dev/null | grep -Eq '^[[:space:]]*(export[[:space:]]+)?COMPOSE_'; then
    die "$EXIT_REFUSED" "${2##*/} définit une variable COMPOSE_* (fichier compose, projet…) : refusé, \
docker compose la lirait et lancerait autre chose que docker-compose.yml"
  fi
  for _var in RMM_DOMAIN RMM_DB_PASSWORD POSTGRES_SUPERUSER_PASSWORD BETTER_AUTH_SECRET; do
    age_decrypt "$1" "$2" 2>/dev/null | grep -q "^$_var=." \
      || die "$EXIT_INTEGRITY" "${2##*/} : $_var absente ou vide"
  done
}

# Contrôle de l'archive du matériel cryptographique contre le manifeste : membres attendus, graine de
# 32 octets dont l'empreinte est celle du manifeste, certificat dont l'empreinte est celle que les agents
# épinglent. La graine ne passe que par des tubes.
check_keys_archive() {
  _id=$1
  _archive=$2
  _manifest=$3
  check_decrypts "$_id" "$_archive"
  _members=$(age_decrypt "$_id" "$_archive" 2>/dev/null | tar -tf - 2>/dev/null | sed 's#^\./##') \
    || die "$EXIT_INTEGRITY" "${_archive##*/} : archive tar illisible"
  printf '%s\n' "$_members" | grep -qx "$SERVER_KEY" \
    || die "$EXIT_INTEGRITY" "${_archive##*/} : $SERVER_KEY absent (identité du serveur perdue)"
  if [ "$(manifest_get "$_manifest" format)" = "$BACKUP_FORMAT" ]; then
    # Format 2 : les fichiers d'identité, rien d'autre (ni paquets ni tmp/).
    _extra=$(printf '%s\n' "$_members" | grep -vx -e "$SERVER_KEY" -e "$TLS_CERT" -e "$TLS_KEY" \
      | head -n 1)
    [ -z "$_extra" ] || die "$EXIT_INTEGRITY" "${_archive##*/} : membre inattendu « $_extra »"
  fi
  _size=$(age_decrypt "$_id" "$_archive" 2>/dev/null | tar -xOf - "$SERVER_KEY" 2>/dev/null | wc -c \
    | tr -d ' ')
  [ "$_size" = 32 ] || die "$EXIT_INTEGRITY" "${_archive##*/} : $SERVER_KEY ne fait pas 32 octets"
  _kh=$(age_decrypt "$_id" "$_archive" 2>/dev/null | tar -xOf - "$SERVER_KEY" 2>/dev/null \
    | sha256_stdin)
  [ "$_kh" = "$(manifest_get "$_manifest" cle_identite_sha256)" ] \
    || die "$EXIT_INTEGRITY" "${_archive##*/} : la clé d'identité n'est pas celle du manifeste"
  if [ "$(manifest_get "$_manifest" certificat_agents_source)" = volume ]; then
    for _member in "$TLS_CERT" "$TLS_KEY"; do
      printf '%s\n' "$_members" | grep -qx "$_member" \
        || die "$EXIT_INTEGRITY" "${_archive##*/} : $_member absent (le serveur refuserait de démarrer)"
    done
    _fp=$(age_decrypt "$_id" "$_archive" 2>/dev/null | tar -xOf - "$TLS_CERT" 2>/dev/null \
      | cert_fingerprint_stdin) || die "$EXIT_INTEGRITY" "${_archive##*/} : $TLS_CERT illisible"
    [ "$_fp" = "$(manifest_get "$_manifest" certificat_agents_sha256)" ] \
      || die "$EXIT_INTEGRITY" "${_archive##*/} : empreinte du certificat différente du manifeste"
  fi
  return 0
}

# Fichiers d'identité présents dans l'archive du matériel (liste séparée par des espaces) : ceux que la
# restauration extrait, à l'exclusion de tout le reste (paquets d'une sauvegarde au format 1).
keys_archive_identity_members() {
  _members=$(age_decrypt "$1" "$2" 2>/dev/null | tar -tf - 2>/dev/null | sed 's#^\./##') || return 1
  _list=""
  for _f in $IDENTITY_FILES; do
    if printf '%s\n' "$_members" | grep -qx "$_f"; then _list="$_list $_f"; fi
  done
  printf '%s\n' "${_list# }"
}

# Vrai si l'archive du matériel (format 1) contient des paquets (packages/sha256/…).
keys_archive_has_packages() {
  age_decrypt "$1" "$2" 2>/dev/null | tar -tf - 2>/dev/null | sed 's#^\./##' \
    | grep -Eq "^$LEGACY_PACKAGES_DIR/$PACKAGES_OBJECTS/[0-9a-f]{64}\$"
}

# Contrôle de l'archive du dépôt de paquets (format 2) : déchiffrement complet, membres limités à
# sha256/ et sha256/<64 hex> (ni tmp/, ni chemin hors du dépôt), nombre de fichiers égal au manifeste.
# Le contenu de chaque fichier est comparé à son nom (empreinte) à la restauration, dans le volume.
check_packages_archive() {
  _id=$1
  _archive=$2
  _manifest=$3
  check_decrypts "$_id" "$_archive"
  _members=$(age_decrypt "$_id" "$_archive" 2>/dev/null | tar -tf - 2>/dev/null | sed 's#^\./##') \
    || die "$EXIT_INTEGRITY" "${_archive##*/} : archive tar illisible"
  _bad=$(printf '%s\n' "$_members" | grep -v '^$' \
    | grep -Evx "$PACKAGES_OBJECTS/?|$PACKAGES_OBJECTS/[0-9a-f]{64}" | head -n 1)
  [ -z "$_bad" ] || die "$EXIT_INTEGRITY" "${_archive##*/} : membre inattendu « $_bad »"
  _count=$(printf '%s\n' "$_members" | grep -Ecx "$PACKAGES_OBJECTS/[0-9a-f]{64}" || true)
  [ "$_count" = "$(manifest_get "$_manifest" paquets_nombre)" ] \
    || die "$EXIT_INTEGRITY" "${_archive##*/} : $_count paquet(s), le manifeste en annonce \
$(manifest_get "$_manifest" paquets_nombre)"
  log "  dépôt de paquets : $_count fichier(s), noms conformes"
  return 0
}

# --- Rotation -----------------------------------------------------------------------------------------

# Garde les N sauvegardes complètes les plus récentes (répertoires rmm-AAAAMMJJTHHMMSSZ munis d'un
# manifeste). Les noms se trient dans l'ordre chronologique. Rien d'autre n'est touché.
rotate_backups() {
  _root=$1
  _keep=$2
  _list=$(for _d in "$_root"/rmm-[0-9]*T[0-9]*Z; do
    [ -f "$_d/$MANIFEST" ] && printf '%s\n' "$_d"
  done | sort)
  _count=$(printf '%s\n' "$_list" | grep -c . || true)
  _excess=$((_count - _keep))
  [ "$_excess" -gt 0 ] || return 0
  printf '%s\n' "$_list" | head -n "$_excess" | while IFS= read -r _old; do
    case ${_old##*/} in
      rmm-[0-9]*T[0-9]*Z) rm -rf "$_old" && log "rotation : ${_old##*/} supprimée" ;;
    esac
  done
}

# --- Docker -------------------------------------------------------------------------------------------
# Tout appel à docker passe par $DOCKER (RMM_DOCKER, remplacé par un faux dans les tests). Les fichiers
# compose sont ceux du répertoire courant, ou COMPOSE_FILE (mode local : voir sauvegarde.md).

dc() {
  "$DOCKER" compose "$@"
}

# Nom du projet compose (`name: rmm` du docker-compose.yml, sauf COMPOSE_PROJECT_NAME).
compose_project() {
  if [ -n "${COMPOSE_PROJECT_NAME:-}" ]; then
    printf '%s\n' "$COMPOSE_PROJECT_NAME"
    return 0
  fi
  _name=$(dc config 2>/dev/null | sed -n 's/^name: *//p' | head -n 1)
  if [ -z "$_name" ]; then
    # Sur une pile vierge (restauration), .env n'existe pas encore et `docker compose config` échoue
    # sur les variables obligatoires : on lit alors la clé `name:` de premier niveau du fichier.
    _name=$(sed -n 's/^name: *\([A-Za-z0-9_-]*\).*/\1/p' "${compose_dir:-.}/docker-compose.yml" 2>/dev/null | head -n 1)
  fi
  printf '%s\n' "$_name"
}

# Volume nommé d'un service, retrouvé par les étiquettes que compose lui pose.
compose_volume() {
  "$DOCKER" volume ls -q --filter "label=com.docker.compose.project=$1" \
    --filter "label=com.docker.compose.volume=$2" | head -n 1
}

# Image outil (sh, tar, sha256sum, chown) : celle de la base, déjà présente sur l'hôte. Lue dans le
# docker-compose.yml lui-même pour fonctionner sans .env (essai de restauration du matériel seul).
tools_image() {
  if [ -n "${RMM_BACKUP_TOOLS_IMAGE:-}" ]; then
    printf '%s\n' "$RMM_BACKUP_TOOLS_IMAGE"
    return 0
  fi
  sed -n 's/^[[:space:]]*image:[[:space:]]*\(postgres:[^[:space:]]*\).*/\1/p' \
    "${COMPOSE_MAIN_FILE:-docker-compose.yml}" | head -n 1
}

# Lance une commande sh dans un conteneur outil jetable, sans réseau, volume monté sur /data.
#   tools_sh <volume> <ro|rw> <commande>
tools_sh() {
  _mode=""
  [ "$2" = ro ] && _mode=":ro"
  "$DOCKER" run --rm -i --network none -v "$1:/data$_mode" "$TOOLS_IMAGE" sh -c "$3"
}

# Empreintes du matériel présent dans un volume : « <sha256 graine> <sha256 certificat|-> ».
# Retour 1 si la graine est absente.
volume_material() {
  _kh=$(tools_sh "$1" ro "test -f /data/$SERVER_KEY && test \$(wc -c < /data/$SERVER_KEY) -eq 32 \
    && sha256sum < /data/$SERVER_KEY" | sed 's/[[:space:]].*$//') || return 1
  is_sha256 "$_kh" || return 1
  _fp=-
  if tools_sh "$1" ro "test -f /data/$TLS_CERT" >/dev/null 2>&1; then
    _fp=$(tools_sh "$1" ro "cat /data/$TLS_CERT" | cert_fingerprint_stdin) || _fp=-
  fi
  printf '%s %s\n' "$_kh" "$_fp"
}

# Commande sh (conteneur outil, volume du dépôt monté sur /data) qui contrôle le dépôt après écriture :
# droits du service, puis chaque fichier de sha256/ comparé à son nom (son empreinte). Affiche le nombre
# de fichiers ; code 4 au premier contenu différent de son empreinte.
# shellcheck disable=SC2016 # développé dans le conteneur outil
PACKAGES_FIX_AND_CHECK='chown -R 65532:65532 /data && chmod 700 /data \
  && { [ ! -d /data/sha256 ] || { chmod 700 /data/sha256 && find /data/sha256 -type f -exec chmod 600 {} +; }; } \
  && n=0 && for f in /data/sha256/*; do [ -f "$f" ] || continue; \
    h=$(sha256sum < "$f" | cut -c1-64); \
    [ "$h" = "${f##*/}" ] || { echo "empreinte différente : ${f##*/}" >&2; exit 4; }; \
    n=$((n + 1)); done && echo "$n"'

# Liste des entrées d'un volume (hors lost+found), une par ligne.
volume_entries() {
  tools_sh "$1" ro "ls -A /data" | grep -vx 'lost+found' || true
}
