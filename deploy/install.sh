#!/bin/sh
# Instance auto-hébergée en une commande, depuis les images publiques (issue #209) : installation,
# vérification de santé, mise à jour. Mêmes fichiers pour toute instance (auto-hébergée ou service
# hébergé) : seules les variables de .env diffèrent.
#
#   sh install.sh [install] --domain exemple.fr --admin-email alice@exemple.fr [options]
#   sh install.sh check  [--dir DIR]
#   sh install.sh update --version X.Y.Z [--dir DIR] [--sans-sauvegarde]
#
# install : prérequis (Docker Engine 27+, compose v2, amd64, ports 80/443, DNS), récupère deploy/ du
#   dépôt AU TAG de la version, écrit .env (0600 ; secrets par generate-secrets.sh, jamais affichés), tire
#   les images publiques, démarre la pile, crée le premier administrateur par la CLI `console-admin
#   bootstrap` (amorcage/ en 0700), puis affiche les adresses et l'empreinte à épingler, lues dans la
#   configuration. Relançable : ne refait que ce qui manque.
#     --domain DOMAINE         domaine de l'instance (noms par défaut console.DOMAINE, agents.DOMAINE)
#     --console-host NOM       nom de la console s'il diffère (ex. rmm.exemple.fr, app.exemple.fr)
#     --agents-host NOM        nom des agents s'il diffère (ex. rmm-agents.exemple.fr)
#     --admin-email ADRESSE    premier administrateur (rôle global admin)
#     --admin-name NOM         son nom affiché (défaut : partie locale de l'adresse)
#     --organisation NOM       nom de l'organisation interne (défaut « Organisation interne »)
#     --admin-password-file F  mot de passe dans un fichier 0600 (sinon : saisi sans écho au terminal,
#                              ou, sans terminal ou avec --yes, généré dans amorcage/mot-de-passe-admin)
#     --version X.Y.Z          version à installer (défaut : dernier tag vX.Y.Z du dépôt)
#     --construire             construire les images sur place (hôte arm64 : 10 à 30 min) au lieu de
#                              tirer les images publiques (linux/amd64 seulement)
#     --yes                    aucune question (automatisation)
# check : conteneurs, images, DNS des deux noms, HTTPS de la console, passage TCP des agents (empreinte
#   vue sur agents:443 = cert-fingerprint), échéance du certificat de la console. Code 1 si un point échoue.
# update : refuse sans sauvegarde récente (RMM_BACKUP_DIR, moins de 24 h) sauf --sans-sauvegarde ; lance
#   deploy/backup/sauvegarder.sh si RMM_BACKUP_DIR, RMM_BACKUP_RECIPIENTS et RMM_BACKUP_SIGNING_KEY sont
#   posées ; bascule deploy/ au tag, met à jour les images, redémarre, vérifie l'empreinte puis la santé.
#
# Options communes : --dir DIR (défaut /opt/rmm, ou RMM_INSTALL_DIR), -h/--help.
# Variables : RMM_REPO_URL (dépôt), RMM_REGISTRY (registre des images publiques), RMM_DOCKER (commande
# docker). Aucun secret n'est accepté en argument ni affiché ; aucune adresse publique n'est écrite en dur.
# Codes de sortie : 0 succès, 1 échec, 2 usage, 3 prérequis, 5 refus. Doc : docs/exploitation/installation.md.
set -eu

EXIT_ERROR=1
EXIT_USAGE=2
EXIT_PREREQ=3
EXIT_REFUSED=5

REPO_URL=${RMM_REPO_URL:-https://github.com/aidalinfo/PROJET-RMM.git}
REGISTRY=${RMM_REGISTRY:-rg.fr-par.scw.cloud/pulsemyit-public}
DOCKER=${RMM_DOCKER:-docker}
READY_TIMEOUT=${RMM_INSTALL_TIMEOUT:-600}
MIN_DOCKER_MAJOR=27
# Âge maximal (minutes) d'une sauvegarde acceptée avant une mise à jour.
BACKUP_MAX_AGE_MIN=1440
# Parties du dépôt récupérées (compose, Caddyfile, rôles PostgreSQL, sauvegarde, et les deux Dockerfile
# que docker-compose.yml désigne) ; --construire prend tout le dépôt.
SPARSE_PATHS="deploy build/server build/console"
ADMIN_PASSWORD_FILE=mot-de-passe-admin
ENROLLMENT_TOKEN_FILE=jeton-interne-postes
BOOTSTRAP_DONE=.amorcage-termine

log() { printf '%s\n' "$*"; }
warn() { printf 'attention : %s\n' "$*" >&2; }
die() {
  _code=$1
  shift
  printf 'erreur : %s\n' "$*" >&2
  exit "$_code"
}

usage() {
  sed -n '2,38p' "$0" | sed 's/^# \{0,1\}//'
  exit "$EXIT_USAGE"
}

# --- Validation des valeurs (toutes écrites dans .env ou dans le YAML d'amorçage) -----------------------

# Nom d'hôte DNS en minuscules, au moins deux étiquettes, sans schéma, port ni chemin.
valid_hostname() {
  [ "${#1}" -le 253 ] || return 1
  printf '%s\n' "$1" | grep -Eqx '([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?'
}

valid_version() {
  printf '%s\n' "$1" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+'
}

valid_email() {
  [ "${#1}" -le 254 ] || return 1
  printf '%s\n' "$1" | grep -Eqx '[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}'
}

# Texte libre placé entre guillemets doubles dans le YAML : ni guillemet, ni barre oblique inverse, ni
# caractère de contrôle (retour à la ligne compris), 1 à 100 caractères.
valid_label() {
  [ -n "$1" ] && [ "${#1}" -le 100 ] || return 1
  case $1 in *\"* | *\\*) return 1 ;; esac
  [ "$(printf '%s' "$1" | wc -l | tr -d ' ')" = 0 ] || return 1
  ! printf '%s' "$1" | LC_ALL=C grep -q '[[:cntrl:]]'
}

lower() { printf '%s' "$1" | tr '[:upper:]' '[:lower:]'; }

# Compare deux versions X.Y.Z : affiche -1, 0 ou 1.
version_cmp() {
  printf '%s\n%s\n' "$1" "$2" | awk -F. '
    NR == 1 { a1 = $1; a2 = $2; a3 = $3 }
    NR == 2 {
      if (a1 != $1) { print (a1 < $1 ? -1 : 1); exit }
      if (a2 != $2) { print (a2 < $2 ? -1 : 1); exit }
      if (a3 != $3) { print (a3 < $3 ? -1 : 1); exit }
      print 0
    }'
}

# Hôte d'une URL (schéma, chemin et port retirés).
url_host() {
  _u=${1#*://}
  _u=${_u%%/*}
  printf '%s' "${_u%:*}"
}

url_scheme() { printf '%s' "${1%%://*}"; }

# --- Fichier .env : lu ligne à ligne, JAMAIS sourcé ; écrit par fichier temporaire 0600 -----------------

env_get() {
  [ -f "$1" ] || return 0
  sed -n "s/^$2=//p" "$1" | tail -n 1
}

# env_set FICHIER CLÉ VALEUR : remplace la ligne CLÉ= (ou, à défaut, le premier exemple commenté #CLÉ=),
# retire les doublons, ou ajoute la ligne. La valeur est validée par l'appelant (aucun caractère spécial).
env_set() {
  _tmp=$(mktemp "$1.XXXXXX")
  if ! awk -v k="$2" -v v="$3" '
    { lines[NR] = $0 }
    END {
      for (i = 1; i <= NR; i++) if (index(lines[i], k "=") == 1) { target = i; break }
      if (!target) for (i = 1; i <= NR; i++) if (index(lines[i], "#" k "=") == 1) { target = i; break }
      for (i = 1; i <= NR; i++) {
        if (i == target) print k "=" v
        else if (index(lines[i], k "=") != 1) print lines[i]
      }
      if (!target) print k "=" v
    }' "$1" > "$_tmp"; then
    rm -f "$_tmp"
    die "$EXIT_ERROR" "écriture de $2 dans $1 impossible"
  fi
  chmod 600 "$_tmp"
  mv "$_tmp" "$1"
}

# Valeur d'une instance existante : jamais changée en silence. Une valeur de modèle (vide ou example.com)
# est remplacée ; une autre valeur différente est un refus (changer de domaine change l'émetteur des
# jetons et les adresses que les agents connaissent : décision de l'exploitant, à la main).
env_set_checked() {
  _cur=$(env_get "$1" "$2")
  [ "$_cur" = "$3" ] && return 0
  case $_cur in
    '' | example.com | console.example.com | agents.example.com) env_set "$1" "$2" "$3" ;;
    *) die "$EXIT_REFUSED" "$2 vaut déjà $_cur dans $1 (demandé : $3) : changer de nom d'hôte se fait à la main (docs/exploitation/installation.md)" ;;
  esac
}

# --- Docker compose ------------------------------------------------------------------------------------

dc() { (cd "$COMPOSE_DIR" && "$DOCKER" compose "$@"); }

# Valeur effective d'une variable d'environnement d'un service, lue dans `docker compose config` : la
# MÊME dérivation que celle qu'appliquent les conteneurs (une seule source). La sortie complète contient
# des mots de passe : elle ne quitte jamais ce tube.
compose_env() {
  dc config "$1" 2>/dev/null | sed -n "s/^ *$2: *//p" | head -n 1 | sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'\$/\1/"
}

# Adresses publiques de l'instance, toutes dérivées de la configuration ; refus si elles se contredisent.
read_addresses() {
  CONSOLE_HOST=$(compose_env caddy RMM_CONSOLE_HOST)
  AGENTS_HOST=$(compose_env caddy RMM_AGENTS_HOST)
  CONSOLE_URL=$(compose_env console BETTER_AUTH_URL)
  JWT_ISSUER=$(compose_env rmm-server RMM_JWT_ISSUER)
  AGENT_URL=$(compose_env rmm-server RMM_AGENT_PUBLIC_URL)
  [ -n "$CONSOLE_HOST" ] && [ -n "$AGENTS_HOST" ] && [ -n "$CONSOLE_URL" ] && [ -n "$AGENT_URL" ] \
    || die "$EXIT_ERROR" "configuration illisible (docker compose config dans $COMPOSE_DIR) : .env complet ?"
  check_addresses
}

check_addresses() {
  [ "$CONSOLE_HOST" != "$AGENTS_HOST" ] \
    || die "$EXIT_REFUSED" "console et agents ont le même nom ($CONSOLE_HOST) : le passage TCP des agents capterait la console"
  valid_hostname "$CONSOLE_HOST" || die "$EXIT_REFUSED" "nom de la console invalide : $CONSOLE_HOST"
  valid_hostname "$AGENTS_HOST" || die "$EXIT_REFUSED" "nom des agents invalide : $AGENTS_HOST"
  [ "$(url_scheme "$CONSOLE_URL")" = https ] && [ "$(url_host "$CONSOLE_URL")" = "$CONSOLE_HOST" ] \
    || die "$EXIT_REFUSED" "RMM_CONSOLE_URL ($CONSOLE_URL) ne désigne pas https://$CONSOLE_HOST : une seule source, RMM_CONSOLE_HOST"
  [ "$JWT_ISSUER" = "$CONSOLE_URL" ] \
    || die "$EXIT_REFUSED" "émetteur des jetons ($JWT_ISSUER) différent de l'URL de la console ($CONSOLE_URL)"
  [ "$(url_scheme "$AGENT_URL")" = wss ] && [ "$(url_host "$AGENT_URL")" = "$AGENTS_HOST" ] \
    || die "$EXIT_REFUSED" "RMM_AGENT_PUBLIC_URL ($AGENT_URL) ne désigne pas wss://$AGENTS_HOST : une seule source, RMM_AGENTS_HOST"
}

fingerprint() {
  dc exec -T rmm-server /usr/local/bin/rmm-server cert-fingerprint 2>/dev/null | tr -d '[:space:]' | tr '[:upper:]' '[:lower:]'
}

# Attend que rmm-server soit prêt (base migrée, tables créées : ce dont l'amorçage a besoin), sonde lue
# depuis Caddy, et que la console tourne. La console n'est pas sondée en HTTP : avec une liste d'IP,
# une requête venue de Caddy sans X-Forwarded-For est refusée (403), à raison.
wait_ready() {
  log "attente des services (au plus ${READY_TIMEOUT} s)…"
  _start=$(date +%s)
  while :; do
    if dc exec -T caddy wget -qO /dev/null http://rmm-server:8080/readyz >/dev/null 2>&1 \
      && dc ps --status running --services 2>/dev/null | grep -qx console; then
      log "services prêts"
      return 0
    fi
    [ $(($(date +%s) - _start)) -lt "$READY_TIMEOUT" ] || {
      dc ps >&2 || true
      die "$EXIT_ERROR" "services pas prêts après ${READY_TIMEOUT} s : docker compose logs rmm-server console-migrate console (dans $COMPOSE_DIR)"
    }
    sleep 5
  done
}

# --- Prérequis -----------------------------------------------------------------------------------------

require_tool() {
  command -v "$1" >/dev/null 2>&1 || die "$EXIT_PREREQ" "outil introuvable : $1${2:+ ($2)}"
}

check_docker() {
  require_tool "$DOCKER" "Docker Engine $MIN_DOCKER_MAJOR ou plus récent : https://docs.docker.com/engine/install/"
  _v=$("$DOCKER" version --format '{{.Server.Version}}' 2>/dev/null) \
    || die "$EXIT_PREREQ" "démon Docker injoignable (droits sur /var/run/docker.sock ? lancer en root ou dans le groupe docker)"
  [ "${_v%%.*}" -ge "$MIN_DOCKER_MAJOR" ] 2>/dev/null \
    || die "$EXIT_PREREQ" "Docker Engine $_v : $MIN_DOCKER_MAJOR ou plus récent attendu (réseau en double pile, docs/exploitation/installation.md § 2)"
  _c=$("$DOCKER" compose version --short 2>/dev/null) || die "$EXIT_PREREQ" "plugin docker compose v2 introuvable"
  _c=${_c#v}
  [ "${_c%%.*}" -ge 2 ] 2>/dev/null || die "$EXIT_PREREQ" "docker compose $_c : v2 ou plus récent attendu"
  log "Docker Engine $_v, compose $_c"
}

check_arch() {
  _m=$(uname -m)
  case $_m in
    x86_64 | amd64) ;;
    aarch64 | arm64)
      [ "$BUILD" = 1 ] || die "$EXIT_PREREQ" "hôte $_m : les images publiques sont linux/amd64 seulement. Relancer avec \
--construire (construction sur place, 10 à 30 min, tout le dépôt), ou installer sur un hôte amd64"
      ;;
    *) die "$EXIT_PREREQ" "architecture $_m non prise en charge (amd64, ou arm64 avec --construire)" ;;
  esac
}

# Ports publiés (RMM_HTTP_PORT / RMM_HTTPS_PORT, ex. 443 ou 0.0.0.0:443) : port seul.
published_port() {
  _p=$(env_get "$ENV_FILE" "$1")
  _p=${_p:-$2}
  printf '%s' "${_p##*:}"
}

check_ports() {
  if dc ps --status running --services 2>/dev/null | grep -qx caddy; then
    return 0 # relance : ports tenus par notre propre Caddy
  fi
  command -v ss >/dev/null 2>&1 || { warn "ss introuvable : ports 80/443 non vérifiés"; return 0; }
  for _port in "$(published_port RMM_HTTP_PORT 80)" "$(published_port RMM_HTTPS_PORT 443)"; do
    if ss -Hltn 2>/dev/null | awk '{ print $4 }' | grep -Eq ":$_port\$"; then
      die "$EXIT_PREREQ" "port $_port déjà utilisé sur cet hôte (ss -ltnp) : Caddy doit le publier (agents et console sur 443)"
    fi
  done
}

# Adresses IP de l'hôte (pour comparer avec le DNS ; derrière un NAT elles diffèrent, d'où un simple avertissement).
local_addresses() {
  if command -v ip >/dev/null 2>&1; then
    ip -o addr show 2>/dev/null | awk '{ sub("/.*", "", $4); print $4 }'
  elif command -v hostname >/dev/null 2>&1; then
    hostname -I 2>/dev/null | tr ' ' '\n'
  fi
}

resolve() {
  command -v getent >/dev/null 2>&1 || return 0
  getent ahosts "$1" 2>/dev/null | awk '{ print $1 }' | sort -u
}

# Résolution d'un nom vers cet hôte : retourne 1 si le nom ne se résout pas, 2 s'il désigne une autre adresse.
dns_status() {
  case $1 in *.localhost) return 0 ;; esac
  command -v getent >/dev/null 2>&1 || return 0
  _ips=$(resolve "$1")
  [ -n "$_ips" ] || return 1
  _mine=$(local_addresses)
  [ -n "$_mine" ] || return 0
  for _ip in $_ips; do
    printf '%s\n' "$_mine" | grep -qx "$_ip" && return 0
  done
  return 2
}

check_dns_warn() {
  for _h in "$@"; do
    _s=0
    dns_status "$_h" || _s=$?
    case $_s in
      1) warn "$_h ne se résout pas encore : enregistrement A/AAAA à créer (le certificat ACME en dépend)" ;;
      2) warn "$_h désigne $(resolve "$_h" | tr '\n' ' ')et pas une adresse de cet hôte (normal derrière un NAT)" ;;
    esac
  done
}

# --- Dépôt ---------------------------------------------------------------------------------------------

latest_version() {
  require_tool git
  _v=$(git ls-remote --tags --refs "$REPO_URL" 'refs/tags/v*' 2>/dev/null \
    | sed -n 's#.*refs/tags/v\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)$#\1#p' \
    | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)
  [ -n "$_v" ] || die "$EXIT_PREREQ" "aucune version vX.Y.Z trouvée sur $REPO_URL : préciser --version"
  printf '%s' "$_v"
}

# Version du dépôt récupéré (tag exact de HEAD), vide sinon.
checkout_version() {
  git -C "$ROOT" describe --tags --exact-match HEAD 2>/dev/null | sed -n 's/^v//p'
}

fetch_repo() {
  require_tool git
  if [ -d "$ROOT/.git" ]; then
    _have=$(checkout_version)
    [ "$_have" = "$VERSION" ] && { log "dépôt déjà au tag v$VERSION ($ROOT)"; return 0; }
    die "$EXIT_REFUSED" "$ROOT est au tag ${_have:-inconnu}, pas v$VERSION : mise à jour par « sh install.sh update --version $VERSION »"
  fi
  if [ -e "$ROOT" ] && [ -n "$(ls -A "$ROOT" 2>/dev/null)" ]; then
    die "$EXIT_REFUSED" "$ROOT existe et n'est pas vide : choisir un autre --dir"
  fi
  log "récupération de v$VERSION ($REPO_URL) dans $ROOT"
  if [ "$BUILD" = 1 ]; then
    git clone --quiet --depth 1 --branch "v$VERSION" "$REPO_URL" "$ROOT"
  else
    git clone --quiet --depth 1 --branch "v$VERSION" --filter=blob:none --sparse "$REPO_URL" "$ROOT" 2>/dev/null \
      || die "$EXIT_PREREQ" "tag v$VERSION introuvable sur $REPO_URL (ou git trop ancien : 2.25 au moins)"
    # shellcheck disable=SC2086 # liste de chemins
    git -C "$ROOT" sparse-checkout set $SPARSE_PATHS
  fi
}

switch_repo() {
  [ -d "$ROOT/.git" ] || die "$EXIT_PREREQ" "$ROOT n'est pas un clone git : mise à jour manuelle (docs/exploitation/installation.md § 10)"
  [ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ] \
    || die "$EXIT_REFUSED" "fichiers suivis modifiés dans $ROOT (git status) : les remettre (git checkout -- .) ou les reporter dans .env"
  git -C "$ROOT" fetch --quiet --depth 1 origin "refs/tags/v$VERSION:refs/tags/v$VERSION" \
    || die "$EXIT_PREREQ" "tag v$VERSION introuvable sur $(git -C "$ROOT" remote get-url origin)"
  git -C "$ROOT" checkout --quiet "v$VERSION"
  log "dépôt basculé au tag v$VERSION"
}

# --- Configuration -------------------------------------------------------------------------------------

supports_free_hostnames() {
  grep -q 'RMM_CONSOLE_HOST:-' "$COMPOSE_DIR/docker-compose.yml"
}

set_images() {
  env_set "$1" RMM_SERVER_IMAGE "$REGISTRY/rmm-server:v$VERSION"
  env_set "$1" RMM_CONSOLE_IMAGE "$REGISTRY/rmm-console:v$VERSION"
  env_set "$1" RMM_CADDY_IMAGE "$REGISTRY/rmm-caddy:v$VERSION"
}

write_env() {
  if [ "$CONSOLE_HOST_OPT$AGENTS_HOST_OPT" != "" ] && ! supports_free_hostnames; then
    die "$EXIT_REFUSED" "la version $VERSION ne lit pas RMM_CONSOLE_HOST / RMM_AGENTS_HOST : noms console.$DOMAIN et \
agents.$DOMAIN seulement, ou une version plus récente"
  fi
  umask 077
  if [ -f "$ENV_FILE" ]; then
    chmod 600 "$ENV_FILE"
    _target=$ENV_FILE
  else
    _target=$(mktemp "$ENV_FILE.XXXXXX")
    cp "$COMPOSE_DIR/.env.example" "$_target"
    chmod 600 "$_target"
  fi
  if [ -n "$DOMAIN" ]; then
    env_set_checked "$_target" RMM_DOMAIN "$DOMAIN"
  fi
  [ -n "$(env_get "$_target" RMM_DOMAIN)" ] || die "$EXIT_USAGE" "--domain manquant"
  [ -z "$CONSOLE_HOST_OPT" ] || env_set_checked "$_target" RMM_CONSOLE_HOST "$CONSOLE_HOST_OPT"
  [ -z "$AGENTS_HOST_OPT" ] || env_set_checked "$_target" RMM_AGENTS_HOST "$AGENTS_HOST_OPT"
  [ "$BUILD" = 1 ] || set_images "$_target"
  sh "$COMPOSE_DIR/generate-secrets.sh" "$_target" >/dev/null
  [ "$_target" = "$ENV_FILE" ] || mv "$_target" "$ENV_FILE"
  log ".env prêt ($ENV_FILE, 0600 ; secrets générés, non affichés)"
}

start_stack() {
  if [ "$BUILD" = 1 ]; then
    log "construction des images sur place (10 à 30 min)…"
    dc build
    dc up -d
  else
    log "téléchargement des images v$VERSION ($REGISTRY)…"
    dc pull --quiet
    # --no-build : jamais de construction qui remplacerait les images publiques sous le même nom.
    dc up -d --no-build
  fi
}

# --- Premier administrateur (CLI existante `console-admin bootstrap`) -----------------------------------

write_bootstrap_file() {
  _yml=$1
  umask 077
  _tmp=$(mktemp "$_yml.XXXXXX")
  {
    printf '%s\n' "# Écrit par deploy/install.sh (issue #209). Format : amorcage.example.yml ; aucun secret ici."
    printf '%s\n' "admin:" "  email: \"$ADMIN_EMAIL\"" "  name: \"$ADMIN_NAME\"" "  password:"
    if [ "$PASSWORD_MODE" = generate ]; then
      printf '%s\n' "    from: generate" "    path: /amorcage/$ADMIN_PASSWORD_FILE"
    else
      printf '%s\n' "    from: stdin"
    fi
    printf '%s\n' "organizations:" "  - slug: interne" "    name: \"$ORGANIZATION\"" "    internal: true" \
      "    groups:" "      - name: Postes" "    enrollmentTokens:" "      - group: Postes" \
      "        label: Installation" "        validDays: 7" "        maxUses: 50" \
      "        output: /amorcage/$ENROLLMENT_TOKEN_FILE"
  } > "$_tmp"
  chmod 600 "$_tmp"
  mv "$_tmp" "$_yml"
}

# Mot de passe saisi deux fois sans écho ; jamais en argument ni dans un fichier.
read_password() {
  [ -t 0 ] || die "$EXIT_USAGE" "pas de terminal pour saisir le mot de passe : --admin-password-file, ou --yes (généré)"
  trap 'stty echo 2>/dev/null' EXIT
  trap 'stty echo 2>/dev/null; printf "\n" >&2; exit 130' INT TERM
  stty -echo
  printf 'Mot de passe du premier administrateur (12 caractères au moins) : ' >&2
  IFS= read -r PASSWORD_1 || PASSWORD_1=
  printf '\nEncore une fois : ' >&2
  IFS= read -r PASSWORD_2 || PASSWORD_2=
  stty echo
  trap - EXIT INT TERM
  printf '\n' >&2
  [ "$PASSWORD_1" = "$PASSWORD_2" ] || die "$EXIT_USAGE" "les deux saisies diffèrent"
  [ "${#PASSWORD_1}" -ge 12 ] || die "$EXIT_USAGE" "12 caractères au moins"
}

check_secret_file() {
  [ -f "$1" ] || die "$EXIT_USAGE" "$1 introuvable"
  # Droits lus par ls (POSIX ; stat diffère entre GNU et BSD), chemin donné par l'exploitant.
  # shellcheck disable=SC2012
  _mode=$(ls -ln "$1" | cut -c5-10)
  [ "$_mode" = "------" ] || die "$EXIT_REFUSED" "$1 est lisible par d'autres comptes : chmod 600 $1"
}

bootstrap() {
  _dir=$COMPOSE_DIR/amorcage
  if [ -d "$_dir" ]; then chmod 700 "$_dir"; else (umask 077 && mkdir "$_dir"); fi
  if [ -f "$_dir/$BOOTSTRAP_DONE" ]; then
    log "premier administrateur : amorçage déjà fait ($_dir)"
    return 0
  fi
  if [ ! -f "$_dir/amorcage.yml" ]; then
    [ -n "$ADMIN_EMAIL" ] || die "$EXIT_USAGE" "--admin-email manquant"
    write_bootstrap_file "$_dir/amorcage.yml"
  fi
  log "création du premier administrateur (console-admin bootstrap)…"
  _run="run --rm -T --user $(id -u):$(id -g) console-admin bootstrap --config /amorcage/amorcage.yml"
  if ! grep -q 'from: stdin' "$_dir/amorcage.yml"; then
    # shellcheck disable=SC2086 # options fixes, sans secret
    dc $_run < /dev/null || die "$EXIT_ERROR" "amorçage en échec (sortie ci-dessus) ; relançable tel quel"
  elif [ -n "$PASSWORD_FILE" ]; then
    # shellcheck disable=SC2086
    dc $_run < "$PASSWORD_FILE" || die "$EXIT_ERROR" "amorçage en échec (sortie ci-dessus) ; relançable tel quel"
  else
    read_password
    # printf est une commande interne : le mot de passe n'apparaît dans aucune liste de processus.
    # shellcheck disable=SC2086
    printf '%s\n' "$PASSWORD_1" | dc $_run || die "$EXIT_ERROR" "amorçage en échec (sortie ci-dessus) ; relançable tel quel"
    PASSWORD_1=''
    PASSWORD_2=''
  fi
  : > "$_dir/$BOOTSTRAP_DONE"
}

# --- Sous-commandes ------------------------------------------------------------------------------------

cmd_install() {
  [ -n "$DOMAIN" ] || [ -f "$ENV_FILE" ] || die "$EXIT_USAGE" "--domain manquant"
  if [ -n "$PASSWORD_FILE" ]; then
    check_secret_file "$PASSWORD_FILE"
    PASSWORD_MODE=stdin
  elif [ "$ASSUME_YES" = 1 ] || [ ! -t 0 ]; then
    PASSWORD_MODE=generate
  else
    PASSWORD_MODE=stdin
  fi
  if [ -z "$ADMIN_EMAIL" ] && [ ! -f "$COMPOSE_DIR/amorcage/amorcage.yml" ]; then
    die "$EXIT_USAGE" "--admin-email manquant (premier administrateur)"
  fi
  [ -n "$ADMIN_NAME" ] || ADMIN_NAME=${ADMIN_EMAIL%@*}
  [ -n "$ADMIN_NAME" ] || ADMIN_NAME=Administrateur
  valid_label "$ADMIN_NAME" || die "$EXIT_USAGE" "--admin-name invalide (ni guillemet, ni barre oblique inverse, 100 caractères au plus)"
  valid_label "$ORGANIZATION" || die "$EXIT_USAGE" "--organisation invalide (ni guillemet, ni barre oblique inverse, 100 caractères au plus)"
  require_tool git
  require_tool openssl "generate-secrets.sh"
  check_arch
  check_docker
  # Relance d'une installation existante : sa version, pas la dernière (qui passe par update).
  [ -n "$VERSION" ] || [ ! -d "$ROOT/.git" ] || VERSION=$(checkout_version)
  [ -n "$VERSION" ] || VERSION=$(latest_version)
  log "version : $VERSION"
  fetch_repo
  check_ports
  write_env
  read_addresses
  check_dns_warn "$CONSOLE_HOST" "$AGENTS_HOST"
  start_stack
  wait_ready
  bootstrap
  _fp=$(fingerprint)
  [ -n "$_fp" ] || die "$EXIT_ERROR" "empreinte du certificat des agents illisible (docker compose exec rmm-server … cert-fingerprint)"
  log ""
  log "Instance prête (v$VERSION)."
  log "  Console              : $CONSOLE_URL"
  log "  Plan agent           : $AGENT_URL"
  log "  Empreinte (--pin)    : $_fp"
  if [ -f "$COMPOSE_DIR/amorcage/$ADMIN_PASSWORD_FILE" ]; then
    log "  Mot de passe admin   : fichier $COMPOSE_DIR/amorcage/$ADMIN_PASSWORD_FILE (0600), à mettre en lieu sûr puis supprimer"
  fi
  [ ! -f "$COMPOSE_DIR/amorcage/$ENROLLMENT_TOKEN_FILE" ] \
    || log "  Jeton d'enrôlement   : fichier $COMPOSE_DIR/amorcage/$ENROLLMENT_TOKEN_FILE (0600, groupe « Postes », 7 jours)"
  log ""
  log "Ensuite : se connecter à la console, publier les binaires de l'agent (docs/exploitation/release.md § 2),"
  log "puis « Ajouter un appareil ». Vérifier la santé à tout moment : sh install.sh check --dir $ROOT"
}

CHECK_FAILED=0
check_ok() { log "ok      $*"; }
check_warn() { log "attention $*"; }
check_fail() { log "ÉCHEC   $*"; CHECK_FAILED=1; }

# openssl s_client borné dans le temps quand timeout existe (un port filtré ne bloque pas check).
tls_probe() {
  if command -v timeout >/dev/null 2>&1; then
    timeout 20 openssl s_client "$@" </dev/null 2>/dev/null
  else
    openssl s_client "$@" </dev/null 2>/dev/null
  fi
}

check_tls_fingerprint() { # hôte de connexion, port, SNI
  tls_probe -connect "$1:$2" -servername "$3" \
    | openssl x509 -noout -fingerprint -sha256 2>/dev/null | sed 's/.*=//' | tr -d ':' | tr '[:upper:]' '[:lower:]'
}

cmd_check() {
  [ -f "$ENV_FILE" ] || die "$EXIT_PREREQ" "$ENV_FILE introuvable : instance non installée dans $ROOT"
  require_tool openssl
  require_tool curl
  read_addresses
  _port=$(published_port RMM_HTTPS_PORT 443)
  _bind=$(env_get "$ENV_FILE" RMM_HTTPS_PORT)
  case $_bind in *:*) _local=${_bind%:*} ;; *) _local=127.0.0.1 ;; esac
  [ "$_local" != 0.0.0.0 ] || _local=127.0.0.1

  _running=$(dc ps --status running --services 2>/dev/null || true)
  for _s in db rmm-server console caddy; do
    if printf '%s\n' "$_running" | grep -qx "$_s"; then check_ok "conteneur $_s en marche"; else check_fail "conteneur $_s arrêté (docker compose ps)"; fi
  done
  _images=$(dc config --images 2>/dev/null | grep -E 'rmm-(server|console|caddy)' | sort -u | tr '\n' ' ')
  check_ok "images : ${_images:-inconnues}"

  _fp=$(fingerprint)
  [ -n "$_fp" ] || check_fail "empreinte du serveur illisible (cert-fingerprint)"
  # Pile seule, sans DNS : passage TCP aiguillé sur le SNI des agents, en local.
  _seen=$(check_tls_fingerprint "$_local" "$_port" "$AGENTS_HOST")
  if [ -n "$_fp" ] && [ "$_seen" = "$_fp" ]; then
    check_ok "passage TCP des agents en local ($_local:$_port, SNI $AGENTS_HOST) : certificat de rmm-server"
  else
    check_fail "passage TCP des agents en local : empreinte vue ${_seen:-aucune}, attendue ${_fp:-inconnue} (Caddyfile, layer4)"
  fi

  for _h in "$CONSOLE_HOST" "$AGENTS_HOST"; do
    _s=0
    dns_status "$_h" || _s=$?
    case $_s in
      0) check_ok "DNS $_h" ;;
      1) check_fail "DNS $_h : ne se résout pas (enregistrement A/AAAA manquant)" ;;
      2) check_warn "DNS $_h : désigne $(resolve "$_h" | tr '\n' ' ')et pas cet hôte (normal derrière un NAT)" ;;
    esac
  done

  # Par le nom public : ce que voit un agent.
  _seen=$(check_tls_fingerprint "$AGENTS_HOST" "$_port" "$AGENTS_HOST")
  if [ -n "$_fp" ] && [ "$_seen" = "$_fp" ]; then
    check_ok "agents $AGENTS_HOST:$_port : empreinte $_fp (celle à épingler)"
  else
    check_fail "agents $AGENTS_HOST:$_port : empreinte vue ${_seen:-aucune (DNS ou port 443 injoignable)}, attendue ${_fp:-inconnue}"
  fi

  _ca=""
  case $CONSOLE_HOST in
    *.localhost)
      # Mode local : autorité interne de Caddy, lue dans le conteneur (jamais de vérification coupée).
      _ca=$(mktemp)
      dc exec -T caddy cat /data/caddy/pki/authorities/local/root.crt > "$_ca" 2>/dev/null || true
      ;;
  esac
  _code=$(curl -sS -o /dev/null -w '%{http_code}' --max-time 20 ${_ca:+--cacert "$_ca"} "$CONSOLE_URL/" 2>/dev/null) || _code=000
  case $_code in
    2?? | 3?? | 403) check_ok "console $CONSOLE_URL : HTTP $_code" ;;
    *) check_fail "console $CONSOLE_URL : HTTP $_code (certificat, DNS, ou console arrêtée)" ;;
  esac
  [ -z "$_ca" ] || rm -f "$_ca"

  _cert=$(tls_probe -connect "$CONSOLE_HOST:$_port" -servername "$CONSOLE_HOST" | openssl x509 2>/dev/null || true)
  if [ -z "$_cert" ]; then
    check_fail "certificat de la console illisible ($CONSOLE_HOST:$_port)"
  else
    _end=$(printf '%s\n' "$_cert" | openssl x509 -noout -enddate | sed 's/^notAfter=//')
    if ! printf '%s\n' "$_cert" | openssl x509 -noout -checkend 0 >/dev/null; then
      check_fail "certificat de la console expiré ($_end)"
    elif ! printf '%s\n' "$_cert" | openssl x509 -noout -checkend 1209600 >/dev/null; then
      check_warn "certificat de la console : échéance proche ($_end), renouvellement ACME à surveiller (journal de caddy)"
    else
      check_ok "certificat de la console valable jusqu'au $_end"
    fi
  fi

  if [ "$CHECK_FAILED" = 0 ]; then log "santé : OK"; else log "santé : ÉCHEC (points ci-dessus)"; exit "$EXIT_ERROR"; fi
}

backup_gate() {
  if [ "$SKIP_BACKUP" = 1 ]; then
    warn "mise à jour SANS sauvegarde (--sans-sauvegarde) : aucun retour arrière possible"
    return 0
  fi
  _bdir=${RMM_BACKUP_DIR:-}
  [ -n "$_bdir" ] || die "$EXIT_REFUSED" "aucune sauvegarde : poser RMM_BACKUP_DIR (et, pour la faire ici, \
RMM_BACKUP_RECIPIENTS et RMM_BACKUP_SIGNING_KEY ; docs/exploitation/sauvegarde.md § 3), ou --sans-sauvegarde"
  _recent=""
  if [ -d "$_bdir" ]; then
    for _b in $(find "$_bdir" -mindepth 1 -maxdepth 1 -type d -name 'rmm-*' -mmin "-$BACKUP_MAX_AGE_MIN" 2>/dev/null | sort); do
      [ -f "$_b/manifeste.txt.sig" ] && _recent=$_b
    done
  fi
  if [ -n "$_recent" ]; then
    log "sauvegarde récente : $_recent"
  elif [ -n "${RMM_BACKUP_RECIPIENTS:-}" ] && [ -n "${RMM_BACKUP_SIGNING_KEY:-}" ]; then
    log "sauvegarde avant mise à jour (deploy/backup/sauvegarder.sh)…"
    sh "$ROOT/deploy/backup/sauvegarder.sh" --compose-dir "$COMPOSE_DIR" \
      || die "$EXIT_ERROR" "sauvegarde en échec : mise à jour annulée, rien n'a changé"
  else
    die "$EXIT_REFUSED" "aucune sauvegarde de moins de 24 h dans $_bdir : la faire (deploy/backup/sauvegarder.sh), \
ou poser RMM_BACKUP_RECIPIENTS et RMM_BACKUP_SIGNING_KEY pour qu'elle soit faite ici"
  fi
}

cmd_update() {
  [ -n "$VERSION" ] || die "$EXIT_USAGE" "--version manquant"
  [ -f "$ENV_FILE" ] || die "$EXIT_PREREQ" "$ENV_FILE introuvable : instance non installée dans $ROOT"
  require_tool git
  check_docker
  _image=$(env_get "$ENV_FILE" RMM_SERVER_IMAGE)
  case $_image in
    "$REGISTRY"/rmm-server:v*) _current=${_image##*:v} ;;
    *) die "$EXIT_REFUSED" "RMM_SERVER_IMAGE (${_image:-construite sur place}) n'est pas une image publique de $REGISTRY : \
mise à jour manuelle (docs/exploitation/installation.md § 10)" ;;
  esac
  valid_version "$_current" || die "$EXIT_PREREQ" "version actuelle illisible dans RMM_SERVER_IMAGE ($_image)"
  case $(version_cmp "$VERSION" "$_current") in
    -1) die "$EXIT_REFUSED" "v$VERSION est antérieure à la version en service (v$_current) : pas de migration descendante, \
retour arrière par restauration (docs/exploitation/sauvegarde.md § 8)" ;;
    0) log "déjà en v$_current : images retirées et services relancés à l'identique" ;;
  esac
  read_addresses # configuration en service cohérente avant toute action
  backup_gate
  _before=$(fingerprint)
  switch_repo
  umask 077
  sh "$COMPOSE_DIR/generate-secrets.sh" "$ENV_FILE" >/dev/null
  set_images "$ENV_FILE"
  read_addresses
  start_stack
  wait_ready
  _after=$(fingerprint)
  if [ -n "$_before" ] && [ "$_before" != "$_after" ]; then
    die "$EXIT_ERROR" "empreinte du certificat des agents changée ($_before -> ${_after:-illisible}) : les agents la refuseront. \
Retour arrière : docs/exploitation/sauvegarde.md § 8"
  fi
  log "v$_current -> v$VERSION : empreinte inchangée"
  log "Retour arrière si besoin : restaurer la sauvegarde d'avant la mise à jour (docs/exploitation/sauvegarde.md § 8)."
  cmd_check
}

# --- Point d'entrée ------------------------------------------------------------------------------------

main() {
  COMMAND=install
  case ${1:-} in
    install | check | update) COMMAND=$1; shift ;;
  esac
  ROOT=${RMM_INSTALL_DIR:-/opt/rmm}
  DOMAIN="" CONSOLE_HOST_OPT="" AGENTS_HOST_OPT="" ADMIN_EMAIL="" ADMIN_NAME=""
  ORGANIZATION="Organisation interne" PASSWORD_FILE="" VERSION="" BUILD=0 ASSUME_YES=0 SKIP_BACKUP=0
  while [ $# -gt 0 ]; do
    case $1 in
      --dir) [ $# -ge 2 ] || usage; ROOT=$2; shift 2 ;;
      --domain) [ $# -ge 2 ] || usage; DOMAIN=$(lower "$2"); shift 2 ;;
      --console-host) [ $# -ge 2 ] || usage; CONSOLE_HOST_OPT=$(lower "$2"); shift 2 ;;
      --agents-host) [ $# -ge 2 ] || usage; AGENTS_HOST_OPT=$(lower "$2"); shift 2 ;;
      --admin-email) [ $# -ge 2 ] || usage; ADMIN_EMAIL=$2; shift 2 ;;
      --admin-name) [ $# -ge 2 ] || usage; ADMIN_NAME=$2; shift 2 ;;
      --organisation) [ $# -ge 2 ] || usage; ORGANIZATION=$2; shift 2 ;;
      --admin-password-file) [ $# -ge 2 ] || usage; PASSWORD_FILE=$2; shift 2 ;;
      --version) [ $# -ge 2 ] || usage; VERSION=${2#v}; shift 2 ;;
      --construire) BUILD=1; shift ;;
      --yes | -y) ASSUME_YES=1; shift ;;
      --sans-sauvegarde) SKIP_BACKUP=1; shift ;;
      --password | --password=* | --admin-password | --admin-password=* | --mot-de-passe | --mot-de-passe=*)
        die "$EXIT_REFUSED" "aucun mot de passe en argument (lisible par tous les comptes de la machine) : \
--admin-password-file FICHIER (0600), saisie sans écho, ou mot de passe généré" ;;
      -h | --help) usage ;;
      *) printf 'option inconnue : %s\n' "$1" >&2; usage ;;
    esac
  done
  [ -z "$DOMAIN" ] || valid_hostname "$DOMAIN" || die "$EXIT_USAGE" "--domain invalide : $DOMAIN (nom DNS, sans https:// ni port)"
  [ -z "$CONSOLE_HOST_OPT" ] || valid_hostname "$CONSOLE_HOST_OPT" || die "$EXIT_USAGE" "--console-host invalide : $CONSOLE_HOST_OPT"
  [ -z "$AGENTS_HOST_OPT" ] || valid_hostname "$AGENTS_HOST_OPT" || die "$EXIT_USAGE" "--agents-host invalide : $AGENTS_HOST_OPT"
  if [ -n "$CONSOLE_HOST_OPT" ] && [ "$CONSOLE_HOST_OPT" = "$AGENTS_HOST_OPT" ]; then
    die "$EXIT_USAGE" "--console-host et --agents-host doivent différer (aiguillage TLS sur le nom)"
  fi
  [ -z "$ADMIN_EMAIL" ] || valid_email "$ADMIN_EMAIL" || die "$EXIT_USAGE" "--admin-email invalide : $ADMIN_EMAIL"
  [ -z "$VERSION" ] || valid_version "$VERSION" || die "$EXIT_USAGE" "--version invalide : $VERSION (X.Y.Z)"
  case $ROOT in /*) ;; *) ROOT=$(pwd)/$ROOT ;; esac
  COMPOSE_DIR=$ROOT/deploy/compose
  ENV_FILE=$COMPOSE_DIR/.env
  case $COMMAND in
    install) cmd_install ;;
    check) cmd_check ;;
    update) cmd_update ;;
  esac
}

# RMM_INSTALL_LIB=1 : fonctions seulement (tests, deploy/tests/run.sh).
if [ "${RMM_INSTALL_LIB:-}" != 1 ]; then
  main "$@"
fi
