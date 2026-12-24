#!/bin/sh
# Faux docker pour deploy/tests/run.sh (aucun démon) : `docker compose config` est confié au VRAI binaire
# compose ($RMM_TEST_COMPOSE, même interpolation que la production) ; le reste est simulé dans
# $FAUX_STATE (pile démarrée, empreinte du serveur) et journalisé dans $FAUX_STATE/journal, une ligne
# par appel, arguments compris (le test vérifie qu'aucun secret n'y passe).
# Droits lus par ls (POSIX), sur des chemins maîtrisés par le test :
# shellcheck disable=SC2012
set -eu

state=${FAUX_STATE:?FAUX_STATE manquant}
printf '%s\n' "$*" >> "$state/journal"

case ${1:-} in
  version) echo "${FAUX_DOCKER_VERSION:-29.1.0}"; exit 0 ;;
  compose) shift ;;
  inspect)
    # inspect --format F <service> : l'identifiant d'un faux conteneur est son nom de service. Image et
    # environnement figés par `up` ($FAUX_STATE/lance.yml), fichiers Compose dans $FAUX_STATE/fichiers.
    [ -f "$state/up" ] || exit 1
    bloc() { awk -v s="  $4:" '/^  [^ ]/ { on = ($0 == s) } on' "$state/lance.yml"; }
    case $3 in
      *compose.service*) echo "$4" ;;
      *config_files*) cat "$state/fichiers" ;;
      *Config.Image*) bloc "$@" | sed -n 's/^    image: //p' ;;
      *Config.Env*) bloc "$@" | sed -n 's/^      \([A-Z_0-9]*\): \(.*\)$/\1=\2/p' | sed 's/="\(.*\)"$/=\1/' ;;
      *) echo "faux docker : inspect inattendu : $*" >&2; exit 99 ;;
    esac
    exit 0
    ;;
  *) echo "faux docker : commande inattendue : $*" >&2; exit 99 ;;
esac

sub=$1
shift
case $sub in
  version) echo "${FAUX_COMPOSE_VERSION:-v5.8.0}" ;;
  config) exec "${RMM_TEST_COMPOSE:?RMM_TEST_COMPOSE manquant}" config "$@" ;;
  pull | build) ;;
  up)
    : > "$state/up"
    "${RMM_TEST_COMPOSE:?RMM_TEST_COMPOSE manquant}" config > "$state/lance.yml"
    printf '%s\n' "$(pwd)/docker-compose.yml" > "$state/fichiers"
    # Empreinte après démarrage : $FAUX_STATE/fp-apres (si présent) remplace l'empreinte (mise à jour ratée).
    if [ -f "$state/fp-apres" ]; then mv "$state/fp-apres" "$state/fp"; fi
    ;;
  ps)
    [ ! -f "$state/ps-refuse" ] || { echo "permission denied" >&2; exit 1; }
    [ -f "$state/up" ] && printf '%s\n' db rmm-server console caddy
    exit 0
    ;;
  exec)
    [ -f "$state/up" ] || { echo "service not running" >&2; exit 1; }
    [ "$1" = -T ] && shift
    service=$1
    shift
    case "$service $*" in
      "rmm-server /usr/local/bin/rmm-server cert-fingerprint") cat "$state/fp" ;;
      "caddy wget"*) ;;
      "caddy cat"*) cat "$state/ca.pem" 2>/dev/null || true ;;
      *) echo "faux docker : exec inattendu : $service $*" >&2; exit 99 ;;
    esac
    ;;
  run)
    [ -f "$state/up" ] || { echo "pile arrêtée" >&2; exit 1; }
    # run --rm -T --user U:G console-admin bootstrap --config /amorcage/amorcage.yml
    [ "$*" = "--rm -T --user $(id -u):$(id -g) console-admin bootstrap --config /amorcage/amorcage.yml" ] \
      || { echo "faux docker : run inattendu : $*" >&2; exit 99; }
    dir=$(pwd)/amorcage
    [ "$(ls -ld "$dir" | cut -c1-10)" = drwx------ ] || { echo "amorcage/ doit être en 0700" >&2; exit 98; }
    [ "$(ls -l "$dir/amorcage.yml" | cut -c1-10)" = -rw------- ] || { echo "amorcage.yml doit être en 0600" >&2; exit 98; }
    # Ce que reçoit la CLI sur l'entrée standard (mot de passe), gardé pour le test.
    cat > "$state/stdin"
    umask 077
    if grep -q 'from: generate' "$dir/amorcage.yml"; then
      printf '%s' 'mot-de-passe-genere-0123456789' > "$dir/mot-de-passe-admin"
    fi
    printf '%s' 'jeton-factice' > "$dir/jeton-interne-postes"
    echo "admin alice : créé"
    ;;
  *) echo "faux docker : compose $sub inattendu" >&2; exit 99 ;;
esac
