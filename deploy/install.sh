#!/bin/sh
# Instance auto-hébergée en une commande, depuis les images publiques (issue #209) : installation,
# vérification de santé, mise à jour. Mêmes fichiers pour toute instance (auto-hébergée ou service
# hébergé) : seules les variables de .env diffèrent.
#
#   sh install.sh [install] --domain exemple.fr --admin-email alice@exemple.fr [options]
#   sh install.sh check  [--dir DIR] [--profil cspn]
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
#     --profil cspn            contrôler À LA PLACE la configuration face au profil candidat CSPN : liste les
#                              écarts, code 1 si l'un est refusé ; ne change rien et n'empêche aucun démarrage
# update : refuse sans sauvegarde récente (RMM_BACKUP_DIR, moins de 24 h) sauf --sans-sauvegarde ; lance
#   deploy/backup/sauvegarder.sh si RMM_BACKUP_DIR, RMM_BACKUP_RECIPIENTS et RMM_BACKUP_SIGNING_KEY sont
#   posées ; bascule deploy/ au tag, met à jour les images, redémarre, vérifie l'empreinte puis la santé.
#
# Options communes : --dir DIR (défaut /opt/rmm, ou RMM_INSTALL_DIR), --lang fr|en, -h/--help.
# Langue des messages : anglais, sauf si LC_ALL, LC_MESSAGES ou LANG commence par fr ; --lang l'impose.
# Variables : RMM_REPO_URL (dépôt), RMM_REGISTRY (registre des images publiques), RMM_DOCKER (commande
# docker). Aucun secret n'est accepté en argument ni affiché ; aucune adresse publique n'est écrite en dur.
# Codes de sortie : 0 succès, 1 échec, 2 usage, 3 prérequis, 5 refus. Doc : docs/exploitation/installation.md.
set -eu

EXIT_ERROR=1
EXIT_USAGE=2
EXIT_PREREQ=3
EXIT_REFUSED=5

REPO_URL=${RMM_REPO_URL:-https://github.com/pulsemyit/Palmi.git}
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

# --- Langue des messages : anglais par défaut, français si la locale (LC_ALL, LC_MESSAGES puis LANG, le
# premier non vide) commence par fr, ou si --lang fr. Seuls les textes changent : jamais le comportement
# ni les codes de sortie. `m "français" "english"` écrit le texte de la langue active.
detect_lang() {
  for _l in "${LC_ALL:-}" "${LC_MESSAGES:-}" "${LANG:-}"; do
    [ -n "$_l" ] || continue
    case $_l in fr | fr[_.@]*) printf fr ;; *) printf en ;; esac
    return 0
  done
  printf en
}
LANG_UI=$(detect_lang)
m() { if [ "$LANG_UI" = fr ]; then printf '%s' "$1"; else printf '%s' "$2"; fi; }

log() { printf '%s\n' "$*"; }
warn() { printf '%s%s\n' "$(m 'attention : ' 'warning: ')" "$*" >&2; }
die() {
  _code=$1
  shift
  printf '%s%s\n' "$(m 'erreur : ' 'error: ')" "$*" >&2
  exit "$_code"
}

usage() {
  if [ "$LANG_UI" = fr ]; then
    sed -n '2,39p' "$0" | sed 's/^# \{0,1\}//'
  else
    usage_en
  fi
  exit "$EXIT_USAGE"
}

usage_en() {
  cat <<'EOF'
Self-hosted instance in one command, from the public images (issue #209): install, health check, update.

  sh install.sh [install] --domain example.com --admin-email alice@example.com [options]
  sh install.sh check  [--dir DIR] [--profil cspn]
  sh install.sh update --version X.Y.Z [--dir DIR] [--sans-sauvegarde]

install: checks prerequisites (Docker Engine 27+, compose v2, amd64, ports 80/443, DNS), fetches deploy/
  of the repository AT THE TAG of the version, writes .env (0600; secrets never displayed), pulls the public
  images, starts the stack, creates the first administrator, then prints the addresses and the fingerprint
  to pin. Can be run again: only does what is missing.
    --domain DOMAIN          instance domain (default names console.DOMAIN, agents.DOMAIN)
    --console-host NAME      console name if it differs (e.g. rmm.example.com)
    --agents-host NAME       agents name if it differs (e.g. rmm-agents.example.com)
    --admin-email ADDRESS    first administrator (global admin role)
    --admin-name NAME        display name (default: local part of the address)
    --organisation NAME      internal organisation name (default "Organisation interne")
    --admin-password-file F  password in a 0600 file (otherwise typed without echo at the terminal, or,
                             without a terminal or with --yes, generated in amorcage/mot-de-passe-admin)
    --version X.Y.Z          version to install (default: latest vX.Y.Z tag of the repository)
    --construire             build the images on the spot (arm64 host: 10 to 30 min) instead of pulling
                             the public images (linux/amd64 only)
    --yes                    no questions (automation)
check: containers, images, DNS of both names, console HTTPS, agents TCP passthrough, certificate expiry.
  Exit code 1 if a point fails.
    --profil cspn            check the configuration against the CSPN candidate profile INSTEAD: lists the
                             deviations, exit code 1 if one is refused; changes nothing, never blocks a start
update: refuses without a recent backup (RMM_BACKUP_DIR, under 24 h) unless --sans-sauvegarde; switches
  deploy/ to the tag, updates the images, restarts, then checks the fingerprint and the health.

Common options: --dir DIR (default /opt/rmm, or RMM_INSTALL_DIR), --lang fr|en, -h/--help.
Language: English unless LC_ALL, LC_MESSAGES or LANG starts with fr; --lang overrides it.
Variables: RMM_REPO_URL, RMM_REGISTRY, RMM_DOCKER. No secret is accepted on the command line or displayed.
Exit codes: 0 success, 1 failure, 2 usage, 3 prerequisites, 5 refused. Doc: docs/exploitation/installation.md.
EOF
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
    die "$EXIT_ERROR" "$(m "écriture de $2 dans $1 impossible" "cannot write $2 in $1")"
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
    *) die "$EXIT_REFUSED" "$(m "$2 vaut déjà $_cur dans $1 (demandé : $3) : changer de nom d'hôte se fait à la main (docs/exploitation/installation.md)" "$2 is already $_cur in $1 (requested: $3): changing a host name is done by hand (docs/exploitation/installation.md)")" ;;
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
    || die "$EXIT_ERROR" "$(m "configuration illisible (docker compose config dans $COMPOSE_DIR) : .env complet ?" "unreadable configuration (docker compose config in $COMPOSE_DIR): is .env complete?")"
  check_addresses
}

check_addresses() {
  [ "$CONSOLE_HOST" != "$AGENTS_HOST" ] \
    || die "$EXIT_REFUSED" "$(m "console et agents ont le même nom ($CONSOLE_HOST) : le passage TCP des agents capterait la console" "console and agents have the same name ($CONSOLE_HOST): the agents TCP passthrough would capture the console")"
  valid_hostname "$CONSOLE_HOST" || die "$EXIT_REFUSED" "$(m "nom de la console invalide : $CONSOLE_HOST" "invalid console name: $CONSOLE_HOST")"
  valid_hostname "$AGENTS_HOST" || die "$EXIT_REFUSED" "$(m "nom des agents invalide : $AGENTS_HOST" "invalid agents name: $AGENTS_HOST")"
  [ "$(url_scheme "$CONSOLE_URL")" = https ] && [ "$(url_host "$CONSOLE_URL")" = "$CONSOLE_HOST" ] \
    || die "$EXIT_REFUSED" "$(m "RMM_CONSOLE_URL ($CONSOLE_URL) ne désigne pas https://$CONSOLE_HOST : une seule source, RMM_CONSOLE_HOST" "RMM_CONSOLE_URL ($CONSOLE_URL) does not point to https://$CONSOLE_HOST: a single source, RMM_CONSOLE_HOST")"
  [ "$JWT_ISSUER" = "$CONSOLE_URL" ] \
    || die "$EXIT_REFUSED" "$(m "émetteur des jetons ($JWT_ISSUER) différent de l'URL de la console ($CONSOLE_URL)" "token issuer ($JWT_ISSUER) differs from the console URL ($CONSOLE_URL)")"
  [ "$(url_scheme "$AGENT_URL")" = wss ] && [ "$(url_host "$AGENT_URL")" = "$AGENTS_HOST" ] \
    || die "$EXIT_REFUSED" "$(m "RMM_AGENT_PUBLIC_URL ($AGENT_URL) ne désigne pas wss://$AGENTS_HOST : une seule source, RMM_AGENTS_HOST" "RMM_AGENT_PUBLIC_URL ($AGENT_URL) does not point to wss://$AGENTS_HOST: a single source, RMM_AGENTS_HOST")"
}

fingerprint() {
  dc exec -T rmm-server /usr/local/bin/rmm-server cert-fingerprint 2>/dev/null | tr -d '[:space:]' | tr '[:upper:]' '[:lower:]'
}

# Attend que rmm-server soit prêt (base migrée, tables créées : ce dont l'amorçage a besoin), sonde lue
# depuis Caddy, et que la console tourne. La console n'est pas sondée en HTTP : avec une liste d'IP,
# une requête venue de Caddy sans X-Forwarded-For est refusée (403), à raison.
wait_ready() {
  log "$(m "attente des services (au plus ${READY_TIMEOUT} s)…" "waiting for services (up to ${READY_TIMEOUT} s)…")"
  _start=$(date +%s)
  while :; do
    if dc exec -T caddy wget -qO /dev/null http://rmm-server:8080/readyz >/dev/null 2>&1 \
      && dc ps --status running --services 2>/dev/null | grep -qx console; then
      log "$(m "services prêts" "services ready")"
      return 0
    fi
    [ $(($(date +%s) - _start)) -lt "$READY_TIMEOUT" ] || {
      dc ps >&2 || true
      die "$EXIT_ERROR" "$(m "services pas prêts après ${READY_TIMEOUT} s : docker compose logs rmm-server console-migrate console (dans $COMPOSE_DIR)" "services not ready after ${READY_TIMEOUT} s: docker compose logs rmm-server console-migrate console (in $COMPOSE_DIR)")"
    }
    sleep 5
  done
}

# --- Prérequis -----------------------------------------------------------------------------------------

require_tool() {
  command -v "$1" >/dev/null 2>&1 || die "$EXIT_PREREQ" "$(m "outil introuvable : $1${2:+ ($2)}" "tool not found: $1${2:+ ($2)}")"
}

check_docker() {
  require_tool "$DOCKER" "Docker Engine $MIN_DOCKER_MAJOR ou plus récent : https://docs.docker.com/engine/install/"
  _v=$("$DOCKER" version --format '{{.Server.Version}}' 2>/dev/null) \
    || die "$EXIT_PREREQ" "$(m "démon Docker injoignable (droits sur /var/run/docker.sock ? lancer en root ou dans le groupe docker)" "Docker daemon unreachable (rights on /var/run/docker.sock? run as root or in the docker group)")"
  [ "${_v%%.*}" -ge "$MIN_DOCKER_MAJOR" ] 2>/dev/null \
    || die "$EXIT_PREREQ" "$(m "Docker Engine $_v : $MIN_DOCKER_MAJOR ou plus récent attendu (réseau en double pile, docs/exploitation/installation.md § 2)" "Docker Engine $_v: $MIN_DOCKER_MAJOR or newer expected (dual-stack network, docs/exploitation/installation.md § 2)")"
  _c=$("$DOCKER" compose version --short 2>/dev/null) || die "$EXIT_PREREQ" "$(m "plugin docker compose v2 introuvable" "docker compose v2 plugin not found")"
  _c=${_c#v}
  [ "${_c%%.*}" -ge 2 ] 2>/dev/null || die "$EXIT_PREREQ" "$(m "docker compose $_c : v2 ou plus récent attendu" "docker compose $_c: v2 or newer expected")"
  log "Docker Engine $_v, compose $_c"
}

check_arch() {
  _m=$(uname -m)
  case $_m in
    x86_64 | amd64) ;;
    aarch64 | arm64)
      [ "$BUILD" = 1 ] || die "$EXIT_PREREQ" "$(m "hôte $_m : les images publiques sont linux/amd64 seulement. Relancer avec \
--construire (construction sur place, 10 à 30 min, tout le dépôt), ou installer sur un hôte amd64" "host $_m: public images are linux/amd64 only. Run again with \
--construire (build on the spot, 10 to 30 min, whole repository), or install on an amd64 host")"
      ;;
    *) die "$EXIT_PREREQ" "$(m "architecture $_m non prise en charge (amd64, ou arm64 avec --construire)" "architecture $_m not supported (amd64, or arm64 with --construire)")" ;;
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
  command -v ss >/dev/null 2>&1 || { warn "$(m "ss introuvable : ports 80/443 non vérifiés" "ss not found: ports 80/443 not checked")"; return 0; }
  for _port in "$(published_port RMM_HTTP_PORT 80)" "$(published_port RMM_HTTPS_PORT 443)"; do
    if ss -Hltn 2>/dev/null | awk '{ print $4 }' | grep -Eq ":$_port\$"; then
      die "$EXIT_PREREQ" "$(m "port $_port déjà utilisé sur cet hôte (ss -ltnp) : Caddy doit le publier (agents et console sur 443)" "port $_port already in use on this host (ss -ltnp): Caddy must publish it (agents and console on 443)")"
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
      1) warn "$(m "$_h ne se résout pas encore : enregistrement A/AAAA à créer (le certificat ACME en dépend)" "$_h does not resolve yet: create an A/AAAA record (the ACME certificate depends on it)")" ;;
      2) warn "$(m "$_h désigne $(resolve "$_h" | tr '\n' ' ')et pas une adresse de cet hôte (normal derrière un NAT)" "$_h points to $(resolve "$_h" | tr '\n' ' ')and not an address of this host (normal behind a NAT)")" ;;
    esac
  done
}

# --- Dépôt ---------------------------------------------------------------------------------------------

latest_version() {
  require_tool git
  _v=$(git ls-remote --tags --refs "$REPO_URL" 'refs/tags/v*' 2>/dev/null \
    | sed -n 's#.*refs/tags/v\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)$#\1#p' \
    | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)
  [ -n "$_v" ] || die "$EXIT_PREREQ" "$(m "aucune version vX.Y.Z trouvée sur $REPO_URL : préciser --version" "no vX.Y.Z version found on $REPO_URL: give --version")"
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
    [ "$_have" = "$VERSION" ] && { log "$(m "dépôt déjà au tag v$VERSION ($ROOT)" "repository already at tag v$VERSION ($ROOT)")"; return 0; }
    die "$EXIT_REFUSED" "$(m "$ROOT est au tag ${_have:-inconnu}, pas v$VERSION : mise à jour par « sh install.sh update --version $VERSION »" "$ROOT is at tag ${_have:-unknown}, not v$VERSION: update with 'sh install.sh update --version $VERSION'")"
  fi
  if [ -e "$ROOT" ] && [ -n "$(ls -A "$ROOT" 2>/dev/null)" ]; then
    die "$EXIT_REFUSED" "$(m "$ROOT existe et n'est pas vide : choisir un autre --dir" "$ROOT exists and is not empty: choose another --dir")"
  fi
  log "$(m "récupération de v$VERSION ($REPO_URL) dans $ROOT" "fetching v$VERSION ($REPO_URL) into $ROOT")"
  if [ "$BUILD" = 1 ]; then
    git clone --quiet --depth 1 --branch "v$VERSION" "$REPO_URL" "$ROOT"
  else
    git clone --quiet --depth 1 --branch "v$VERSION" --filter=blob:none --sparse "$REPO_URL" "$ROOT" 2>/dev/null \
      || die "$EXIT_PREREQ" "$(m "tag v$VERSION introuvable sur $REPO_URL (ou git trop ancien : 2.25 au moins)" "tag v$VERSION not found on $REPO_URL (or git too old: 2.25 at least)")"
    # shellcheck disable=SC2086 # liste de chemins
    git -C "$ROOT" sparse-checkout set $SPARSE_PATHS
  fi
}

switch_repo() {
  [ -d "$ROOT/.git" ] || die "$EXIT_PREREQ" "$(m "$ROOT n'est pas un clone git : mise à jour manuelle (docs/exploitation/installation.md § 10)" "$ROOT is not a git clone: manual update (docs/exploitation/installation.md § 10)")"
  [ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ] \
    || die "$EXIT_REFUSED" "$(m "fichiers suivis modifiés dans $ROOT (git status) : les remettre (git checkout -- .) ou les reporter dans .env" "tracked files modified in $ROOT (git status): restore them (git checkout -- .) or move the changes to .env")"
  git -C "$ROOT" fetch --quiet --depth 1 origin "refs/tags/v$VERSION:refs/tags/v$VERSION" \
    || die "$EXIT_PREREQ" "$(m "tag v$VERSION introuvable sur $(git -C "$ROOT" remote get-url origin)" "tag v$VERSION not found on $(git -C "$ROOT" remote get-url origin)")"
  git -C "$ROOT" checkout --quiet "v$VERSION"
  log "$(m "dépôt basculé au tag v$VERSION" "repository switched to tag v$VERSION")"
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
    die "$EXIT_REFUSED" "$(m "la version $VERSION ne lit pas RMM_CONSOLE_HOST / RMM_AGENTS_HOST : noms console.$DOMAIN et \
agents.$DOMAIN seulement, ou une version plus récente" "version $VERSION does not read RMM_CONSOLE_HOST / RMM_AGENTS_HOST: only the names console.$DOMAIN and \
agents.$DOMAIN, or a newer version")"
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
  [ -n "$(env_get "$_target" RMM_DOMAIN)" ] || die "$EXIT_USAGE" "$(m "--domain manquant" "--domain missing")"
  [ -z "$CONSOLE_HOST_OPT" ] || env_set_checked "$_target" RMM_CONSOLE_HOST "$CONSOLE_HOST_OPT"
  [ -z "$AGENTS_HOST_OPT" ] || env_set_checked "$_target" RMM_AGENTS_HOST "$AGENTS_HOST_OPT"
  [ "$BUILD" = 1 ] || set_images "$_target"
  sh "$COMPOSE_DIR/generate-secrets.sh" "$_target" >/dev/null
  [ "$_target" = "$ENV_FILE" ] || mv "$_target" "$ENV_FILE"
  log "$(m ".env prêt ($ENV_FILE, 0600 ; secrets générés, non affichés)" ".env ready ($ENV_FILE, 0600; secrets generated, not displayed)")"
}

start_stack() {
  if [ "$BUILD" = 1 ]; then
    log "$(m "construction des images sur place (10 à 30 min)…" "building images on the spot (10 to 30 min)…")"
    dc build
    dc up -d
  else
    log "$(m "téléchargement des images v$VERSION ($REGISTRY)…" "downloading images v$VERSION ($REGISTRY)…")"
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
  [ -t 0 ] || die "$EXIT_USAGE" "$(m "pas de terminal pour saisir le mot de passe : --admin-password-file, ou --yes (généré)" "no terminal to type the password: --admin-password-file, or --yes (generated)")"
  trap 'stty echo 2>/dev/null' EXIT
  trap 'stty echo 2>/dev/null; printf "\n" >&2; exit 130' INT TERM
  stty -echo
  printf '%s' "$(m 'Mot de passe du premier administrateur (12 caractères au moins) : ' 'First administrator password (at least 12 characters): ')" >&2
  IFS= read -r PASSWORD_1 || PASSWORD_1=
  printf '\n%s' "$(m 'Encore une fois : ' 'Once more: ')" >&2
  IFS= read -r PASSWORD_2 || PASSWORD_2=
  stty echo
  trap - EXIT INT TERM
  printf '\n' >&2
  [ "$PASSWORD_1" = "$PASSWORD_2" ] || die "$EXIT_USAGE" "$(m "les deux saisies diffèrent" "the two entries differ")"
  [ "${#PASSWORD_1}" -ge 12 ] || die "$EXIT_USAGE" "$(m "12 caractères au moins" "at least 12 characters")"
}

check_secret_file() {
  [ -f "$1" ] || die "$EXIT_USAGE" "$(m "$1 introuvable" "$1 not found")"
  # Droits lus par ls (POSIX ; stat diffère entre GNU et BSD), chemin donné par l'exploitant.
  # shellcheck disable=SC2012
  _mode=$(ls -ln "$1" | cut -c5-10)
  [ "$_mode" = "------" ] || die "$EXIT_REFUSED" "$(m "$1 est lisible par d'autres comptes : chmod 600 $1" "$1 is readable by other accounts: chmod 600 $1")"
}

bootstrap() {
  _dir=$COMPOSE_DIR/amorcage
  if [ -d "$_dir" ]; then chmod 700 "$_dir"; else (umask 077 && mkdir "$_dir"); fi
  if [ -f "$_dir/$BOOTSTRAP_DONE" ]; then
    log "$(m "premier administrateur : amorçage déjà fait ($_dir)" "first administrator: bootstrap already done ($_dir)")"
    return 0
  fi
  if [ ! -f "$_dir/amorcage.yml" ]; then
    [ -n "$ADMIN_EMAIL" ] || die "$EXIT_USAGE" "$(m "--admin-email manquant" "--admin-email missing")"
    write_bootstrap_file "$_dir/amorcage.yml"
  fi
  log "$(m "création du premier administrateur (console-admin bootstrap)…" "creating the first administrator (console-admin bootstrap)…")"
  _run="run --rm -T --user $(id -u):$(id -g) console-admin bootstrap --config /amorcage/amorcage.yml"
  if ! grep -q 'from: stdin' "$_dir/amorcage.yml"; then
    # shellcheck disable=SC2086 # options fixes, sans secret
    dc $_run < /dev/null || die "$EXIT_ERROR" "$(m "amorçage en échec (sortie ci-dessus) ; relançable tel quel" "bootstrap failed (output above); can be run again as is")"
  elif [ -n "$PASSWORD_FILE" ]; then
    # shellcheck disable=SC2086
    dc $_run < "$PASSWORD_FILE" || die "$EXIT_ERROR" "$(m "amorçage en échec (sortie ci-dessus) ; relançable tel quel" "bootstrap failed (output above); can be run again as is")"
  else
    read_password
    # printf est une commande interne : le mot de passe n'apparaît dans aucune liste de processus.
    # shellcheck disable=SC2086
    printf '%s\n' "$PASSWORD_1" | dc $_run || die "$EXIT_ERROR" "$(m "amorçage en échec (sortie ci-dessus) ; relançable tel quel" "bootstrap failed (output above); can be run again as is")"
    PASSWORD_1=''
    PASSWORD_2=''
  fi
  : > "$_dir/$BOOTSTRAP_DONE"
}

# --- Sous-commandes ------------------------------------------------------------------------------------

cmd_install() {
  [ -n "$DOMAIN" ] || [ -f "$ENV_FILE" ] || die "$EXIT_USAGE" "$(m "--domain manquant" "--domain missing")"
  if [ -n "$PASSWORD_FILE" ]; then
    check_secret_file "$PASSWORD_FILE"
    PASSWORD_MODE=stdin
  elif [ "$ASSUME_YES" = 1 ] || [ ! -t 0 ]; then
    PASSWORD_MODE=generate
  else
    PASSWORD_MODE=stdin
  fi
  if [ -z "$ADMIN_EMAIL" ] && [ ! -f "$COMPOSE_DIR/amorcage/amorcage.yml" ]; then
    die "$EXIT_USAGE" "$(m "--admin-email manquant (premier administrateur)" "--admin-email missing (first administrator)")"
  fi
  [ -n "$ADMIN_NAME" ] || ADMIN_NAME=${ADMIN_EMAIL%@*}
  [ -n "$ADMIN_NAME" ] || ADMIN_NAME=Administrateur
  valid_label "$ADMIN_NAME" || die "$EXIT_USAGE" "$(m "--admin-name invalide (ni guillemet, ni barre oblique inverse, 100 caractères au plus)" "invalid --admin-name (no double quote, no backslash, 100 characters at most)")"
  valid_label "$ORGANIZATION" || die "$EXIT_USAGE" "$(m "--organisation invalide (ni guillemet, ni barre oblique inverse, 100 caractères au plus)" "invalid --organisation (no double quote, no backslash, 100 characters at most)")"
  require_tool git
  require_tool openssl "generate-secrets.sh"
  check_arch
  check_docker
  # Relance d'une installation existante : sa version, pas la dernière (qui passe par update).
  [ -n "$VERSION" ] || [ ! -d "$ROOT/.git" ] || VERSION=$(checkout_version)
  [ -n "$VERSION" ] || VERSION=$(latest_version)
  log "$(m "version : $VERSION" "version: $VERSION")"
  fetch_repo
  check_ports
  write_env
  read_addresses
  check_dns_warn "$CONSOLE_HOST" "$AGENTS_HOST"
  start_stack
  wait_ready
  bootstrap
  _fp=$(fingerprint)
  [ -n "$_fp" ] || die "$EXIT_ERROR" "$(m "empreinte du certificat des agents illisible (docker compose exec rmm-server … cert-fingerprint)" "agents certificate fingerprint unreadable (docker compose exec rmm-server … cert-fingerprint)")"
  log ""
  log "$(m "Instance prête (v$VERSION)." "Instance ready (v$VERSION).")"
  log "$(m "  Console              : $CONSOLE_URL" "  Console              : $CONSOLE_URL")"
  log "$(m "  Plan agent           : $AGENT_URL" "  Agent endpoint       : $AGENT_URL")"
  log "$(m "  Empreinte (--pin)    : $_fp" "  Fingerprint (--pin)  : $_fp")"
  if [ -f "$COMPOSE_DIR/amorcage/$ADMIN_PASSWORD_FILE" ]; then
    log "$(m "  Mot de passe admin   : fichier $COMPOSE_DIR/amorcage/$ADMIN_PASSWORD_FILE (0600), à mettre en lieu sûr puis supprimer" "  Admin password       : file $COMPOSE_DIR/amorcage/$ADMIN_PASSWORD_FILE (0600), store it safely then delete it")"
  fi
  [ ! -f "$COMPOSE_DIR/amorcage/$ENROLLMENT_TOKEN_FILE" ] \
    || log "$(m "  Jeton d'enrôlement   : fichier $COMPOSE_DIR/amorcage/$ENROLLMENT_TOKEN_FILE (0600, groupe « Postes », 7 jours)" "  Enrollment token     : file $COMPOSE_DIR/amorcage/$ENROLLMENT_TOKEN_FILE (0600, group Postes, 7 days)")"
  log ""
  log "$(m "Ensuite : se connecter à la console, publier les binaires de l'agent (docs/exploitation/release.md § 2)," "Next: sign in to the console, publish the agent binaries (docs/exploitation/release.md § 2),")"
  log "$(m "puis « Ajouter un appareil ». Vérifier la santé à tout moment : sh install.sh check --dir $ROOT" "then Add a device. Check health at any time: sh install.sh check --dir $ROOT")"
}

CHECK_FAILED=0
check_ok() { log "$(m 'ok     ' 'ok     ') $*"; }
check_warn() { log "$(m 'attention' 'warning  ') $*"; }
check_fail() { log "$(m 'ÉCHEC  ' 'FAILED  ') $*"; CHECK_FAILED=1; }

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
  [ -f "$ENV_FILE" ] || die "$EXIT_PREREQ" "$(m "$ENV_FILE introuvable : instance non installée dans $ROOT" "$ENV_FILE not found: no instance installed in $ROOT")"
  require_tool openssl
  require_tool curl
  read_addresses
  _port=$(published_port RMM_HTTPS_PORT 443)
  _bind=$(env_get "$ENV_FILE" RMM_HTTPS_PORT)
  case $_bind in *:*) _local=${_bind%:*} ;; *) _local=127.0.0.1 ;; esac
  [ "$_local" != 0.0.0.0 ] || _local=127.0.0.1

  _running=$(dc ps --status running --services 2>/dev/null || true)
  for _s in db rmm-server console caddy; do
    if printf '%s\n' "$_running" | grep -qx "$_s"; then check_ok "$(m "conteneur $_s en marche" "container $_s running")"; else check_fail "$(m "conteneur $_s arrêté (docker compose ps)" "container $_s stopped (docker compose ps)")"; fi
  done
  _images=$(dc config --images 2>/dev/null | grep -E 'rmm-(server|console|caddy)' | sort -u | tr '\n' ' ')
  check_ok "$(m "images : ${_images:-inconnues}" "images: ${_images:-unknown}")"

  _fp=$(fingerprint)
  [ -n "$_fp" ] || check_fail "$(m "empreinte du serveur illisible (cert-fingerprint)" "server fingerprint unreadable (cert-fingerprint)")"
  # Pile seule, sans DNS : passage TCP aiguillé sur le SNI des agents, en local.
  _seen=$(check_tls_fingerprint "$_local" "$_port" "$AGENTS_HOST")
  if [ -n "$_fp" ] && [ "$_seen" = "$_fp" ]; then
    check_ok "$(m "passage TCP des agents en local ($_local:$_port, SNI $AGENTS_HOST) : certificat de rmm-server" "local agents TCP passthrough ($_local:$_port, SNI $AGENTS_HOST): rmm-server certificate")"
  else
    check_fail "$(m "passage TCP des agents en local : empreinte vue ${_seen:-aucune}, attendue ${_fp:-inconnue} (Caddyfile, layer4)" "local agents TCP passthrough: fingerprint seen ${_seen:-none}, expected ${_fp:-unknown} (Caddyfile, layer4)")"
  fi

  for _h in "$CONSOLE_HOST" "$AGENTS_HOST"; do
    _s=0
    dns_status "$_h" || _s=$?
    case $_s in
      0) check_ok "DNS $_h" ;;
      1) check_fail "$(m "DNS $_h : ne se résout pas (enregistrement A/AAAA manquant)" "DNS $_h: does not resolve (A/AAAA record missing)")" ;;
      2) check_warn "$(m "DNS $_h : désigne $(resolve "$_h" | tr '\n' ' ')et pas cet hôte (normal derrière un NAT)" "DNS $_h: points to $(resolve "$_h" | tr '\n' ' ')and not this host (normal behind a NAT)")" ;;
    esac
  done

  # Par le nom public : ce que voit un agent.
  _seen=$(check_tls_fingerprint "$AGENTS_HOST" "$_port" "$AGENTS_HOST")
  if [ -n "$_fp" ] && [ "$_seen" = "$_fp" ]; then
    check_ok "$(m "agents $AGENTS_HOST:$_port : empreinte $_fp (celle à épingler)" "agents $AGENTS_HOST:$_port: fingerprint $_fp (the one to pin)")"
  else
    check_fail "$(m "agents $AGENTS_HOST:$_port : empreinte vue ${_seen:-aucune (DNS ou port 443 injoignable)}, attendue ${_fp:-inconnue}" "agents $AGENTS_HOST:$_port: fingerprint seen ${_seen:-none (DNS or port 443 unreachable)}, expected ${_fp:-unknown}")"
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
    *) check_fail "$(m "console $CONSOLE_URL : HTTP $_code (certificat, DNS, ou console arrêtée)" "console $CONSOLE_URL: HTTP $_code (certificate, DNS, or console stopped)")" ;;
  esac
  [ -z "$_ca" ] || rm -f "$_ca"

  _cert=$(tls_probe -connect "$CONSOLE_HOST:$_port" -servername "$CONSOLE_HOST" | openssl x509 2>/dev/null || true)
  if [ -z "$_cert" ]; then
    check_fail "$(m "certificat de la console illisible ($CONSOLE_HOST:$_port)" "console certificate unreadable ($CONSOLE_HOST:$_port)")"
  else
    _end=$(printf '%s\n' "$_cert" | openssl x509 -noout -enddate | sed 's/^notAfter=//')
    if ! printf '%s\n' "$_cert" | openssl x509 -noout -checkend 0 >/dev/null; then
      check_fail "$(m "certificat de la console expiré ($_end)" "console certificate expired ($_end)")"
    elif ! printf '%s\n' "$_cert" | openssl x509 -noout -checkend 1209600 >/dev/null; then
      check_warn "$(m "certificat de la console : échéance proche ($_end), renouvellement ACME à surveiller (journal de caddy)" "console certificate: expiry close ($_end), watch the ACME renewal (caddy log)")"
    else
      check_ok "$(m "certificat de la console valable jusqu'au $_end" "console certificate valid until $_end")"
    fi
  fi

  if [ "$CHECK_FAILED" = 0 ]; then log "$(m "santé : OK" "health: OK")"; else log "$(m "santé : ÉCHEC (points ci-dessus)" "health: FAILED (items above)")"; exit "$EXIT_ERROR"; fi
}

# --- Conformité au profil candidat CSPN (check --profil cspn, issue #71) ---------------------------------
# Constate, n'agit pas : rien n'est modifié ni arrêté, et le démarrage de la pile n'en dépend pas. Règles N1
# à N16 : docs/certification/cspn/06-installation-securisee.md § 8. Le produit n'a pas de mode certifié : ce
# contrôle n'en active aucun et n'en suppose aucun. Il lit la configuration effective, donc AVANT le premier
# démarrage aussi, puis la compare à celle des conteneurs en marche (un .env corrigé sans `up` ne protège rien).

PROFILE_REFUSALS=0
PROFILE_ALERTS=0
profile_refuse() { _r=$1; shift; check_fail "$_r : $*"; PROFILE_REFUSALS=$((PROFILE_REFUSALS + 1)); }
profile_alert() { _r=$1; shift; check_warn "$_r : $*"; PROFILE_ALERTS=$((PROFILE_ALERTS + 1)); }

# Valeur d'une variable d'un service dans $CONF (sortie de `docker compose config`, qui contient des secrets :
# elle reste dans une variable du shell et des tubes, jamais en argument ni à l'écran).
conf_env() {
  printf '%s\n' "$CONF" | awk -v s="$1:" -v k="      $2:" '
    /^[^ ]/ { top = $1; svc = ""; env = 0 }
    top == "services:" && /^  [^ ]/ { svc = $1; env = 0 }
    svc == s && /^    [^ ]/ { env = ($1 == "environment:") }
    svc == s && env && index($0, k) == 1 { v = substr($0, length(k) + 1); sub(/^ +/, "", v); print v }' \
    | sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'\$/\1/"
}

# Valeur d'une clé simple d'un service, à toute profondeur (image, ipv4_address…).
conf_key() {
  printf '%s\n' "$CONF" | awk -v s="$1:" -v k="$2:" '
    /^[^ ]/ { top = $1; svc = "" }
    top == "services:" && /^  [^ ]/ { svc = $1 }
    top == "services:" && svc == s && $1 == k && !seen { print $2; seen = 1 }' | tr -d "\"'"
}

# Ports publiés : une ligne « service port-du-conteneur » par publication.
conf_ports() {
  printf '%s\n' "$CONF" | awk '
    /^[^ ]/ { top = $1; svc = "" }
    top == "services:" && /^  [^ ]/ { svc = $1; sub(/:$/, "", svc) }
    top == "services:" && $1 == "target:" { target = $2 }
    top == "services:" && $1 == "published:" { print svc, target }'
}

# cidr_findings PLAGES RÉSEAUX_INTERNES : une ligne « règle plage » par plage non admise. N5 illisible ; N2
# trop large (moins de 8 bits en IPv4, de 16 en IPv6 : 0.0.0.0/1 et 128.0.0.0/1 valent 0.0.0.0/0) ; N3 en
# recouvrement avec un réseau interne. L'IPv4 écrite en IPv6 (::ffff:…) est refusée : Caddy et la console ne
# la lisent pas de la même façon.
cidr_findings() {
  printf '%s\n' "$1" | awk '{ for (i = 1; i <= NF; i++) print $i }' | awk -v internal="$2" '
    function bin(n, w,   s) { s = ""; while (w-- > 0) { s = (n % 2) s; n = int(n / 2) } return s }
    function hex(h,   i, d, n) {
      if (length(h) < 1 || length(h) > 4) return -1
      n = 0; h = tolower(h)
      for (i = 1; i <= length(h); i++) { d = index("0123456789abcdef", substr(h, i, 1)); if (!d) return -1; n = n * 16 + d - 1 }
      return n
    }
    function v4(a,   p, i, s) {
      if (split(a, p, ".") != 4) return ""
      s = ""
      for (i = 1; i <= 4; i++) { if (p[i] !~ /^(0|[1-9][0-9]*)$/ || length(p[i]) > 3 || p[i] + 0 > 255) return ""; s = s bin(p[i] + 0, 8) }
      return s
    }
    function groups(t,   p, n, i, s, g) {
      if (t == "") { count = 0; return "" }
      n = split(t, p, ":"); s = ""
      for (i = 1; i <= n; i++) { g = hex(p[i]); if (g < 0) { bad = 1; return "" } s = s bin(g, 16) }
      count = n
      return s
    }
    function v6(a,   at, left, right, nl, nr, i) {
      bad = 0; at = index(a, "::")
      if (!at) { left = groups(a); return (bad || count != 8) ? "" : left }
      left = groups(substr(a, 1, at - 1)); nl = count
      if (bad) return ""
      right = groups(substr(a, at + 2)); nr = count
      if (bad || nl + nr > 7) return ""
      for (i = nl + nr; i < 8; i++) left = left bin(0, 16)
      return left right
    }
    # Bits du réseau (préfixe seul) dans net, famille dans family ; 0 si la plage est illisible.
    function parse(c,   p, n, a, len) {
      n = split(c, p, "/")
      if (n > 2 || n < 1) return 0
      family = index(p[1], ":") ? 6 : 4
      a = family == 6 ? v6(p[1]) : v4(p[1])
      if (a == "") return 0
      len = length(a)
      if (n == 2) { if (p[2] !~ /^(0|[1-9][0-9]*)$/ || length(p[2]) > 3 || p[2] + 0 > len) return 0; len = p[2] + 0 }
      if (family == 6 && len >= 96 && substr(a, 1, 96) == bin(0, 80) bin(65535, 16)) return 0
      net = substr(a, 1, len)
      return 1
    }
    BEGIN {
      n = split(internal, item, " ")
      for (i = 1; i <= n; i++) if (parse(item[i])) { inet[++m] = net; ifam[m] = family }
    }
    !parse($0) { print "N5", $0; next }
    {
      if (length(net) < (family == 4 ? 8 : 16)) { print "N2", $0; next }
      for (i = 1; i <= m; i++) if (ifam[i] == family) {
        short = length(net) < length(inet[i]) ? length(net) : length(inet[i])
        if (substr(net, 1, short) == substr(inet[i], 1, short)) { print "N3", $0; break }
      }
    }'
}

profile_ip_list() {
  _raw=$(conf_env console RMM_CONSOLE_ALLOWED_CIDRS)
  _list=$(conf_env caddy RMM_PROXY_ALLOWED_IPS)
  if [ -z "$_raw" ] || [ -z "$(printf '%s' "$_list" | tr -d ' \t')" ]; then
    profile_refuse N1 "$(m "RMM_CONSOLE_ALLOWED_CIDRS est vide, la console est ouverte à toute adresse" "RMM_CONSOLE_ALLOWED_CIDRS is empty, the console is open to any address")"
    return 0
  fi
  case $_list in
    *,*)
      profile_refuse N4 "$(m "RMM_CONSOLE_ALLOWED_CIDRS contient une virgule : séparer les plages par des espaces, sinon Caddy ne démarre pas" "RMM_CONSOLE_ALLOWED_CIDRS contains a comma: separate ranges with spaces, otherwise Caddy does not start")"
      return 0
      ;;
  esac
  _subnets=$(printf '%s\n' "$CONF" | sed -n 's/^ *- subnet: *//p' | tr -d "\"'" | tr '\n' ' ')
  _bad=$(cidr_findings "$_list" "$_subnets")
  if [ -z "$_bad" ]; then
    check_ok "$(m "liste d'IP de la console : $_list" "console IP allow list: $_list")"
    return 0
  fi
  while read -r _rule _range; do
    case $_rule in
      N2) profile_refuse N2 "$(m "$_range est trop large (au moins /8 en IPv4, /16 en IPv6)" "$_range is too wide (at least /8 in IPv4, /16 in IPv6)")" ;;
      N3) profile_refuse N3 "$(m "$_range recouvre le réseau interne de la pile ($_subnets)" "$_range overlaps the internal network of the stack ($_subnets)")" ;;
      N5) profile_refuse N5 "$(m "plage illisible : $_range" "unreadable range: $_range")" ;;
    esac
  done <<LISTE
$_bad
LISTE
}

profile_options() {
  _before=$PROFILE_REFUSALS
  _url=$(conf_env console BETTER_AUTH_URL)
  case $_url in
    https://*) ;;
    *) profile_refuse N6 "$(m "l'URL de la console n'est pas en https:// ($_url)" "the console URL is not https:// ($_url)")" ;;
  esac
  if [ -n "$(conf_env rmm-server RMM_MCP_RESOURCE)$(conf_env console RMM_MCP_RESOURCE)$(conf_env caddy RMM_MCP_PUBLIC_PATHS)" ]; then
    profile_refuse N7 "$(m "RMM_MCP_RESOURCE est renseignée : serveur MCP servi, hors profil" "RMM_MCP_RESOURCE is set: MCP server served, outside the profile")"
  fi
  _hosted=0
  for _s in rmm-server console; do
    [ "$(conf_env "$_s" RMM_HOSTING_MODE)" = self-hosted ] || _hosted=1
  done
  [ "$_hosted" = 0 ] || profile_refuse N8 "$(m "RMM_HOSTING_MODE doit valoir self-hosted" "RMM_HOSTING_MODE must be self-hosted")"
  _set=$(profile_set STRIPE_SECRET_KEY STRIPE_WEBHOOK_SECRET RMM_BILLING_PLANS RMM_BILLING_STRIPE_MODE)
  [ -z "$_set" ] || profile_alert N9 "$(m "variables de facturation à vider :$_set" "billing variables to empty:$_set")"
  _set=$(profile_set NUXT_PUBLIC_FEEDBACK_ENDPOINT NUXT_PUBLIC_FEEDBACK_PROJECT_KEY NUXT_PUBLIC_FEEDBACK_SCRIPT_URL \
    BREVO_API_KEY RMM_ESIGN_OPENAPI_URL RMM_ESIGN_OPENAPI_TOKEN RMM_ESIGN_OPENAPI_CALLBACK_SECRET RMM_COMPANY_REGISTRY_URL)
  [ "$(conf_env console RMM_SIGNUP_MODE)" = invitation ] || _set="$_set RMM_SIGNUP_MODE"
  [ -z "$_set" ] || profile_refuse N10 "$(m "options hors profil renseignées :$_set" "options outside the profile are set:$_set")"
  [ "$PROFILE_REFUSALS" != "$_before" ] || check_ok "$(m "URL en HTTPS, auto-hébergement, options hors profil coupées" "HTTPS URL, self-hosted, options outside the profile off")"
}

# Noms (jamais les valeurs) des variables de la console qui sont renseignées, chacun précédé d'une espace.
profile_set() {
  for _k in "$@"; do [ -z "$(conf_env console "$_k")" ] || printf ' %s' "$_k"; done
}

# Avant toute lecture de la configuration : une surcharge peut suffire à la rendre illisible, et la cause
# doit être dite.
profile_overrides() {
  _extra=""
  if [ -n "${COMPOSE_FILE:-}$(env_get "$ENV_FILE" COMPOSE_FILE)" ]; then _extra=" COMPOSE_FILE"; fi
  for _f in compose.yaml compose.yml compose.override.yaml compose.override.yml docker-compose.override.yaml docker-compose.override.yml; do
    [ ! -e "$COMPOSE_DIR/$_f" ] || _extra="$_extra $_f"
  done
  [ -z "$_extra" ] || profile_refuse N11 "$(m "surcharge de docker-compose.yml :$_extra" "docker-compose.yml is overridden:$_extra")"
}

profile_stack() {
  _before=$PROFILE_REFUSALS
  _ports=$(conf_ports | grep -Evx 'caddy (80|443)' | tr '\n' ';' || true)
  [ -z "$_ports" ] || profile_refuse N11 "$(m "ports publiés en plus de 80 et 443 : $_ports" "ports published besides 80 and 443: $_ports")"

  for _s in db rmm-server console caddy; do
    _i=$(conf_key "$_s" image)
    printf '%s\n' "$_i" | grep -Eq '@sha256:[0-9a-f]{64}$' \
      || profile_refuse N12 "$(m "image de $_s non désignée par une empreinte : $_i" "$_s image not designated by a digest: $_i")"
  done

  _proxy="$(conf_key caddy ipv4_address)/32,$(conf_key caddy ipv6_address)/128"
  for _s in rmm-server console; do
    [ "$(conf_env "$_s" RMM_TRUSTED_PROXIES)" = "$_proxy" ] \
      || profile_refuse N13 "$(m "proxys de confiance de $_s différents des adresses de Caddy ($_proxy)" "trusted proxies of $_s differ from the Caddy addresses ($_proxy)")"
  done
  if _changed=$(git -C "$ROOT" status --porcelain --untracked-files=no -- deploy 2>/dev/null); then
    [ -z "$_changed" ] || profile_refuse N13 "$(m "fichiers livrés modifiés sous deploy/ (git status) : $(printf '%s' "$_changed" | awk '{ print $NF }' | tr '\n' ' ')" "delivered files modified under deploy/ (git status): $(printf '%s' "$_changed" | awk '{ print $NF }' | tr '\n' ' ')")"
  else
    profile_alert N13 "$(m "fichiers livrés non comparés (git absent, ou $ROOT n'est pas un clone lisible par ce compte)" "delivered files not compared (git missing, or $ROOT is not a clone readable by this account)")"
  fi
  [ "$PROFILE_REFUSALS" != "$_before" ] || check_ok "$(m "ports 80 et 443, images par empreinte, proxy de confiance = Caddy" "ports 80 and 443, images by digest, trusted proxy = Caddy")"
}

profile_files() {
  _before=$PROFILE_REFUSALS
  _dir=$COMPOSE_DIR/amorcage
  for _f in "$ENV_FILE" "$_dir"; do
    [ -e "$_f" ] || continue
    # shellcheck disable=SC2012 # droits lus par ls (POSIX), chemins fixes
    [ "$(ls -ldn "$_f" | cut -c5-10)" = "------" ] \
      || profile_refuse N14 "$(m "$_f est accessible à d'autres comptes" "$_f is accessible to other accounts")"
  done
  _left=""
  for _f in "$_dir"/*; do
    [ -f "$_f" ] && [ "${_f##*/}" != amorcage.yml ] || continue
    _left="$_left ${_f##*/}"
  done
  [ -z "$_left" ] || profile_alert N15 "$(m "fichiers à mettre en lieu sûr puis effacer dans amorcage/ :$_left" "files to store safely then delete in amorcage/:$_left")"
  [ "$PROFILE_REFUSALS" != "$_before" ] || check_ok "$(m "droits de .env et amorcage/" ".env and amorcage/ permissions")"

  _dry=$(conf_env rmm-server RMM_RETENTION_DRY_RUN)
  [ "$_dry" = false ] || profile_alert N16 "$(m "RMM_RETENTION_DRY_RUN=$_dry : aucune purge" "RMM_RETENTION_DRY_RUN=$_dry: nothing is purged")"
  _level=$(conf_env rmm-server RMM_LOG)
  case $_level in
    info | warn | error) ;;
    *) profile_alert N16 "$(m "RMM_LOG=$_level : journal plus bavard que info" "RMM_LOG=$_level: log more verbose than info")" ;;
  esac
}

# Conteneurs en marche : même image, mêmes réglages contrôlés et même fichier Compose que la configuration.
profile_running() {
  _before=$PROFILE_REFUSALS
  if ! _ids=$(dc ps --status running -q 2>/dev/null); then
    profile_refuse "$(m 'pile' 'stack')" "$(m "état des conteneurs illisible (droits sur Docker ?) : rien ne prouve ce qui tourne" "container state unreadable (Docker rights?): nothing proves what is running")"
    return 0
  fi
  if [ -z "$_ids" ]; then
    log "$(m "pile arrêtée : seule la configuration écrite est contrôlée" "stack stopped: only the written configuration is checked")"
    return 0
  fi
  for _id in $_ids; do
    _s=$("$DOCKER" inspect --format '{{index .Config.Labels "com.docker.compose.service"}}' "$_id" 2>/dev/null) || _s=""
    case $_s in
      caddy) _keys="RMM_PROXY_ALLOWED_IPS RMM_MCP_PUBLIC_PATHS" ;;
      console) _keys="RMM_CONSOLE_ALLOWED_CIDRS RMM_TRUSTED_PROXIES BETTER_AUTH_URL RMM_MCP_RESOURCE RMM_HOSTING_MODE RMM_SIGNUP_MODE BREVO_API_KEY NUXT_PUBLIC_FEEDBACK_ENDPOINT NUXT_PUBLIC_FEEDBACK_SCRIPT_URL" ;;
      rmm-server) _keys="RMM_TRUSTED_PROXIES RMM_MCP_RESOURCE RMM_HOSTING_MODE" ;;
      *) _keys="" ;;
    esac
    _files=$("$DOCKER" inspect --format '{{index .Config.Labels "com.docker.compose.project.config_files"}}' "$_id" 2>/dev/null) || _files=""
    case $_files in
      *,* | "") _bad=1 ;;
      */docker-compose.yml) _bad=0 ;;
      *) _bad=1 ;;
    esac
    [ "$_bad" = 0 ] || profile_refuse N11 "$(m "conteneur ${_s:-$_id} lancé avec d'autres fichiers Compose : ${_files:-inconnus}" "container ${_s:-$_id} started with other Compose files: ${_files:-unknown}")"
    [ -n "$_keys" ] || continue
    _diff=""
    [ "$("$DOCKER" inspect --format '{{.Config.Image}}' "$_id" 2>/dev/null)" = "$(conf_key "$_s" image)" ] || _diff=" image"
    # L'environnement contient des secrets : gardé en variable, seuls les NOMS qui diffèrent sont affichés.
    _env=$("$DOCKER" inspect --format '{{range .Config.Env}}{{println .}}{{end}}' "$_id" 2>/dev/null) || _env=""
    for _k in $_keys; do
      [ "$(printf '%s\n' "$_env" | sed -n "s/^$_k=//p")" = "$(conf_env "$_s" "$_k")" ] || _diff="$_diff $_k"
    done
    [ -z "$_diff" ] || profile_refuse "$(m 'pile' 'stack')" "$(m "le conteneur $_s ne tourne pas avec la configuration écrite (docker compose up -d --no-build) :$_diff" "container $_s does not run with the written configuration (docker compose up -d --no-build):$_diff")"
  done
  [ "$PROFILE_REFUSALS" != "$_before" ] || check_ok "$(m "conteneurs en marche : mêmes images et mêmes réglages que la configuration" "running containers: same images and settings as the configuration")"
}

cmd_check_profile() {
  [ -f "$ENV_FILE" ] || die "$EXIT_PREREQ" "$(m "$ENV_FILE introuvable : instance non installée dans $ROOT" "$ENV_FILE not found: no instance installed in $ROOT")"
  require_tool "$DOCKER"
  profile_overrides
  # L'erreur de compose n'est pas recopiée : elle peut citer une ligne de .env.
  CONF=$(dc config 2>/dev/null) \
    || die "$EXIT_ERROR" "$(m "configuration refusée par docker compose, rien n'a pu être contrôlé : « docker compose config --quiet » dans $COMPOSE_DIR" "configuration refused by docker compose, nothing could be checked: 'docker compose config --quiet' in $COMPOSE_DIR")"
  profile_ip_list
  profile_options
  profile_stack
  profile_files
  profile_running
  log "$(m "Portée : configuration de la pile seulement. Restent à contrôler à la main l'hôte, les empreintes face au manifeste, l'accès réseau et l'agent (docs/certification/cspn/06-installation-securisee.md § 7)." "Scope: stack configuration only. The host, the digests against the manifest, network access and the agent remain to be checked by hand (docs/certification/cspn/06-installation-securisee.md § 7).")"
  if [ "$PROFILE_REFUSALS" = 0 ]; then
    log "$(m "profil cspn : aucun écart refusé, $PROFILE_ALERTS alerte(s)" "cspn profile: no refused deviation, $PROFILE_ALERTS alert(s)")"
  else
    log "$(m "profil cspn : NON CONFORME, $PROFILE_REFUSALS écart(s) refusé(s), $PROFILE_ALERTS alerte(s)" "cspn profile: NOT COMPLIANT, $PROFILE_REFUSALS refused deviation(s), $PROFILE_ALERTS alert(s)")"
    exit "$EXIT_ERROR"
  fi
}

backup_gate() {
  if [ "$SKIP_BACKUP" = 1 ]; then
    warn "$(m "mise à jour SANS sauvegarde (--sans-sauvegarde) : aucun retour arrière possible" "update WITHOUT backup (--sans-sauvegarde): no way back")"
    return 0
  fi
  _bdir=${RMM_BACKUP_DIR:-}
  [ -n "$_bdir" ] || die "$EXIT_REFUSED" "$(m "aucune sauvegarde : poser RMM_BACKUP_DIR (et, pour la faire ici, \
RMM_BACKUP_RECIPIENTS et RMM_BACKUP_SIGNING_KEY ; docs/exploitation/sauvegarde.md § 3), ou --sans-sauvegarde" "no backup: set RMM_BACKUP_DIR (and, to make it here, \
RMM_BACKUP_RECIPIENTS and RMM_BACKUP_SIGNING_KEY; docs/exploitation/sauvegarde.md § 3), or --sans-sauvegarde")"
  _recent=""
  if [ -d "$_bdir" ]; then
    for _b in $(find "$_bdir" -mindepth 1 -maxdepth 1 -type d -name 'rmm-*' -mmin "-$BACKUP_MAX_AGE_MIN" 2>/dev/null | sort); do
      [ -f "$_b/manifeste.txt.sig" ] && _recent=$_b
    done
  fi
  if [ -n "$_recent" ]; then
    log "$(m "sauvegarde récente : $_recent" "recent backup: $_recent")"
  elif [ -n "${RMM_BACKUP_RECIPIENTS:-}" ] && [ -n "${RMM_BACKUP_SIGNING_KEY:-}" ]; then
    log "$(m "sauvegarde avant mise à jour (deploy/backup/sauvegarder.sh)…" "backup before update (deploy/backup/sauvegarder.sh)…")"
    sh "$ROOT/deploy/backup/sauvegarder.sh" --compose-dir "$COMPOSE_DIR" \
      || die "$EXIT_ERROR" "$(m "sauvegarde en échec : mise à jour annulée, rien n'a changé" "backup failed: update cancelled, nothing changed")"
  else
    die "$EXIT_REFUSED" "$(m "aucune sauvegarde de moins de 24 h dans $_bdir : la faire (deploy/backup/sauvegarder.sh), \
ou poser RMM_BACKUP_RECIPIENTS et RMM_BACKUP_SIGNING_KEY pour qu'elle soit faite ici" "no backup less than 24 h old in $_bdir: make one (deploy/backup/sauvegarder.sh), \
or set RMM_BACKUP_RECIPIENTS and RMM_BACKUP_SIGNING_KEY so it is made here")"
  fi
}

cmd_update() {
  [ -n "$VERSION" ] || die "$EXIT_USAGE" "$(m "--version manquant" "--version missing")"
  [ -f "$ENV_FILE" ] || die "$EXIT_PREREQ" "$(m "$ENV_FILE introuvable : instance non installée dans $ROOT" "$ENV_FILE not found: no instance installed in $ROOT")"
  require_tool git
  check_docker
  _image=$(env_get "$ENV_FILE" RMM_SERVER_IMAGE)
  case $_image in
    "$REGISTRY"/rmm-server:v*) _current=${_image##*:v} ;;
    *) die "$EXIT_REFUSED" "$(m "RMM_SERVER_IMAGE (${_image:-construite sur place}) n'est pas une image publique de $REGISTRY : \
mise à jour manuelle (docs/exploitation/installation.md § 10)" "RMM_SERVER_IMAGE (${_image:-built on the spot}) is not a public image of $REGISTRY: \
manual update (docs/exploitation/installation.md § 10)")" ;;
  esac
  valid_version "$_current" || die "$EXIT_PREREQ" "$(m "version actuelle illisible dans RMM_SERVER_IMAGE ($_image)" "current version unreadable in RMM_SERVER_IMAGE ($_image)")"
  case $(version_cmp "$VERSION" "$_current") in
    -1) die "$EXIT_REFUSED" "$(m "v$VERSION est antérieure à la version en service (v$_current) : pas de migration descendante, \
retour arrière par restauration (docs/exploitation/sauvegarde.md § 8)" "v$VERSION is older than the running version (v$_current): no downward migration, \
roll back by restoring (docs/exploitation/sauvegarde.md § 8)")" ;;
    0) log "$(m "déjà en v$_current : images retirées et services relancés à l'identique" "already at v$_current: images pulled and services restarted unchanged")" ;;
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
    die "$EXIT_ERROR" "$(m "empreinte du certificat des agents changée ($_before -> ${_after:-illisible}) : les agents la refuseront. \
Retour arrière : docs/exploitation/sauvegarde.md § 8" "agents certificate fingerprint changed ($_before -> ${_after:-unreadable}): agents will refuse it. \
Roll back: docs/exploitation/sauvegarde.md § 8")"
  fi
  log "$(m "v$_current -> v$VERSION : empreinte inchangée" "v$_current -> v$VERSION: fingerprint unchanged")"
  log "$(m "Retour arrière si besoin : restaurer la sauvegarde d'avant la mise à jour (docs/exploitation/sauvegarde.md § 8)." "Roll back if needed: restore the backup taken before the update (docs/exploitation/sauvegarde.md § 8).")"
  cmd_check
}

# --- Point d'entrée ------------------------------------------------------------------------------------

# --lang fr|en, lue avant tout autre message pour que même les erreurs d'arguments soient dans la langue.
set_lang_from_args() {
  while [ $# -gt 0 ]; do
    case $1 in
      --lang) [ $# -ge 2 ] || usage; _want=$2; shift 2 ;;
      --lang=*) _want=${1#--lang=}; shift ;;
      *) shift; continue ;;
    esac
    case $_want in
      fr | en) LANG_UI=$_want ;;
      *) die "$EXIT_USAGE" "$(m "--lang invalide : $_want (fr ou en)" "invalid --lang: $_want (fr or en)")" ;;
    esac
  done
}

main() {
  COMMAND=install
  case ${1:-} in
    install | check | update) COMMAND=$1; shift ;;
  esac
  ROOT=${RMM_INSTALL_DIR:-/opt/rmm}
  DOMAIN="" CONSOLE_HOST_OPT="" AGENTS_HOST_OPT="" ADMIN_EMAIL="" ADMIN_NAME=""
  ORGANIZATION="Organisation interne" PASSWORD_FILE="" VERSION="" BUILD=0 ASSUME_YES=0 SKIP_BACKUP=0 PROFILE=""
  set_lang_from_args "$@"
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
      --profil) [ $# -ge 2 ] || usage; PROFILE=$2; shift 2 ;;
      --construire) BUILD=1; shift ;;
      --lang) [ $# -ge 2 ] || usage; shift 2 ;; # déjà lue par set_lang_from_args
      --lang=*) shift ;;
      --yes | -y) ASSUME_YES=1; shift ;;
      --sans-sauvegarde) SKIP_BACKUP=1; shift ;;
      --password | --password=* | --admin-password | --admin-password=* | --mot-de-passe | --mot-de-passe=*)
        die "$EXIT_REFUSED" "$(m "aucun mot de passe en argument (lisible par tous les comptes de la machine) : \
--admin-password-file FICHIER (0600), saisie sans écho, ou mot de passe généré" "no password on the command line (readable by every account on the machine): \
--admin-password-file FILE (0600), hidden prompt, or generated password")" ;;
      -h | --help) usage ;;
      *) printf '%s%s\n' "$(m 'option inconnue : ' 'unknown option: ')" "$1" >&2; usage ;;
    esac
  done
  [ -z "$DOMAIN" ] || valid_hostname "$DOMAIN" || die "$EXIT_USAGE" "$(m "--domain invalide : $DOMAIN (nom DNS, sans https:// ni port)" "invalid --domain: $DOMAIN (DNS name, without https:// or port)")"
  [ -z "$CONSOLE_HOST_OPT" ] || valid_hostname "$CONSOLE_HOST_OPT" || die "$EXIT_USAGE" "$(m "--console-host invalide : $CONSOLE_HOST_OPT" "invalid --console-host: $CONSOLE_HOST_OPT")"
  [ -z "$AGENTS_HOST_OPT" ] || valid_hostname "$AGENTS_HOST_OPT" || die "$EXIT_USAGE" "$(m "--agents-host invalide : $AGENTS_HOST_OPT" "invalid --agents-host: $AGENTS_HOST_OPT")"
  if [ -n "$CONSOLE_HOST_OPT" ] && [ "$CONSOLE_HOST_OPT" = "$AGENTS_HOST_OPT" ]; then
    die "$EXIT_USAGE" "$(m "--console-host et --agents-host doivent différer (aiguillage TLS sur le nom)" "--console-host and --agents-host must differ (TLS routing on the name)")"
  fi
  [ -z "$ADMIN_EMAIL" ] || valid_email "$ADMIN_EMAIL" || die "$EXIT_USAGE" "$(m "--admin-email invalide : $ADMIN_EMAIL" "invalid --admin-email: $ADMIN_EMAIL")"
  [ -z "$VERSION" ] || valid_version "$VERSION" || die "$EXIT_USAGE" "$(m "--version invalide : $VERSION (X.Y.Z)" "invalid --version: $VERSION (X.Y.Z)")"
  if [ -n "$PROFILE" ]; then
    [ "$COMMAND" = check ] || die "$EXIT_USAGE" "$(m "--profil ne s'emploie qu'avec check" "--profil only applies to check")"
    [ "$PROFILE" = cspn ] || die "$EXIT_USAGE" "$(m "--profil inconnu : $PROFILE (cspn)" "unknown --profil: $PROFILE (cspn)")"
  fi
  case $ROOT in /*) ;; *) ROOT=$(pwd)/$ROOT ;; esac
  COMPOSE_DIR=$ROOT/deploy/compose
  ENV_FILE=$COMPOSE_DIR/.env
  case $COMMAND in
    install) cmd_install ;;
    check) if [ -n "$PROFILE" ]; then cmd_check_profile; else cmd_check; fi ;;
    update) cmd_update ;;
  esac
}

# RMM_INSTALL_LIB=1 : fonctions seulement (tests, deploy/tests/run.sh).
if [ "${RMM_INSTALL_LIB:-}" != 1 ]; then
  main "$@"
fi
