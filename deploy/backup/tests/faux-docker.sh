#!/bin/sh
# Faux `docker` des tests (RMM_DOCKER) : simule, dans $FAUX_ETAT, ce que les scripts de sauvegarde
# demandent à docker et à la pile compose, et journalise chaque appel ($FAUX_ETAT/journal) pour que les
# tests vérifient l'ORDRE des opérations (matériel restauré avant tout démarrage de rmm-server).
#
# État : volumes/<nom>/ (volumes nommés : rmm_server-data, rmm_packages-data, rmm_db-data), cree
# (conteneurs créés), en-marche-<service>.
# Comme le vrai rmm-server (crates/server-gateway/src/identity.rs), un démarrage ou un
# `cert-fingerprint` sur un volume sans clé d'identité GÉNÈRE une nouvelle identité.
# Variables : FAUX_PG_DUMP_ECHEC=1 (pg_dump échoue), FAUX_TABLES=<n> (tables déjà en base),
# FAUX_IMAGES="<image> …" (seules images présentes pour `image inspect` ; absente : toutes présentes),
# FAUX_RECORD_ECHEC=1 (`rmm-server record-backup` refusé).
# Les psql et pg_restore ne sont reconnus qu'avec le search_path figé (issue #149) et sous le rôle attendu
# (issues #301, #368) : `postgres` pour le catalogue seulement et avant la restauration, `rmm_server` (créé par
# db-roles, lancé avant) pour restaurer le schéma rmm et lire rmm.machines, `rmm` pour restaurer auth et public
# et purger les sessions. FAUX_SOMMAIRE=<fichier> : lignes ajoutées au sommaire du vidage (faux-pg_restore.sh) ;
# FAUX_SANS_AUTH=1 : vidage antérieur au schéma auth.
set -eu

etat=${FAUX_ETAT:?FAUX_ETAT manquant}
printf '%s\n' "$*" >> "$etat/journal"
volumes="$etat/volumes"
mkdir -p "$volumes"

# Premier démarrage simulé de rmm-server : crée ce qui manque, comme identity.rs, et les répertoires
# du dépôt de paquets (store.rs) quand le volume packages-data existe.
serveur_demarre() {
  p="$volumes/rmm_packages-data"
  [ ! -d "$p" ] || mkdir -p "$p/sha256" "$p/tmp"
  d="$volumes/rmm_server-data"
  mkdir -p "$d"
  [ -f "$d/server-identity.key" ] || openssl rand 32 > "$d/server-identity.key"
  if [ ! -f "$d/agent-tls.crt" ]; then
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 1 \
      -subj "/CN=rmm agents" -keyout "$d/agent-tls.key" -out "$d/agent-tls.crt" 2>/dev/null
  fi
}

empreinte() {
  openssl x509 -in "$1" -outform DER | openssl dgst -sha256 -r | sed 's/ .*//'
}

if [ "${1:-}" = compose ]; then
  shift
  case "$*" in
    config*) printf 'name: rmm\nservices:\n  db:\n' ;;
    "ps -a -q") [ ! -f "$etat/cree" ] || printf 'ctr-db\nctr-rmm-server\n' ;;
    "ps -q") [ ! -f "$etat/cree" ] || printf 'ctr-db\nctr-rmm-server\n' ;;
    "ps -q rmm-server") [ ! -f "$etat/cree" ] || echo ctr-rmm-server ;;
    "ps --status running -q "*) [ ! -f "$etat/en-marche-${5}" ] || echo "ctr-$5" ;;
    create | "create rmm-server")
      touch "$etat/cree"
      mkdir -p "$volumes/rmm_server-data" "$volumes/rmm_db-data" "$volumes/rmm_packages-data"
      ;;
    "up -d --wait db") touch "$etat/en-marche-db" ;;
    "up -d")
      touch "$etat/en-marche-db" "$etat/en-marche-rmm-server"
      serveur_demarre
      ;;
    "exec -T db pg_dump"*)
      [ "${FAUX_PG_DUMP_ECHEC:-0}" = 0 ] || { echo "pg_dump: erreur simulée" >&2; exit 1; }
      # Plus gros qu'un tube : un lecteur qui s'arrête tôt interrompt vraiment age.
      printf 'PGDMP-faux-vidage-%s' "$(date +%s)"
      head -c 1048576 /dev/zero
      ;;
    "exec "*" db "*postgres*)
      # Superutilisateur : jamais sur une base restaurée, jamais sur autre chose que le catalogue.
      [ ! -f "$etat/base-restauree" ] \
        || { echo "session superutilisateur sur la base restaurée : $*" >&2; exit 98; }
      case "$*" in
        "exec -T --env PGOPTIONS=-c search_path=pg_catalog,pg_temp db psql --username=postgres "*"from pg_tables "*)
          echo "${FAUX_TABLES:-0}" ;;
        *) echo "session superutilisateur non prévue : $*" >&2; exit 98 ;;
      esac
      ;;
    "exec -T --env PGOPTIONS=-c search_path=pg_catalog,pg_temp db psql --username=rmm_server "*"from rmm.machines")
      [ -f "$etat/en-marche-rmm-server" ] || { echo 'role "rmm_server" does not exist' >&2; exit 2; }
      echo 3
      ;;
    "exec -T --env PGOPTIONS=-c search_path=pg_catalog,pg_temp db psql --username=rmm "*"delete from auth.session"*) touch "$etat/sessions-purgees" ;;
    "run --rm --no-deps -T db-roles") touch "$etat/roles-poses" ;;
    "exec -T --env PGOPTIONS=-c search_path=pg_catalog,pg_temp db sh -c pg_restore "*)
      # La vraie commande du conteneur, avec un faux pg_restore (faux-pg_restore.sh) dans le PATH.
      mkdir -p "$etat/bin"
      cp "$(dirname "$0")/faux-pg_restore.sh" "$etat/bin/pg_restore"
      chmod +x "$etat/bin/pg_restore"
      shift 6
      PATH="$etat/bin:$PATH" sh "$@"
      ;;
    "exec -T --env PGOPTIONS=-c search_path=pg_catalog,pg_temp db psql --username=rmm_server "*"revoke all on schema rmm from public, rmm")
      [ -f "$etat/base-restauree" ] || { echo "schéma rmm fermé avant sa restauration" >&2; exit 98; } ;;
    "exec -T --env PGOPTIONS=-c search_path=pg_catalog,pg_temp db psql --username=rmm "*"create schema auth")
      [ -f "$etat/base-restauree" ] || { echo "schéma auth créé avant la restauration de rmm" >&2; exit 98; }
      touch "$etat/auth-cree" ;;
    "exec -T rmm-server /usr/local/bin/rmm-server cert-fingerprint")
      serveur_demarre
      empreinte "$volumes/rmm_server-data/agent-tls.crt"
      ;;
    "exec -T rmm-server /usr/local/bin/rmm-server record-backup "*)
      # Déclaration d'une sauvegarde : journalisée (arguments vérifiés par le test) ;
      # FAUX_RECORD_ECHEC=1 simule un refus du serveur.
      [ "${FAUX_RECORD_ECHEC:-0}" = 0 ] || { echo "refus simulé" >&2; exit 1; }
      echo "sauvegarde enregistrée"
      ;;
    "logs"*) ;;
    *) echo "faux docker compose : appel non prévu : $*" >&2; exit 99 ;;
  esac
  exit 0
fi

case "${1:-}" in
  volume)
    case "$2" in
      ls)
        # volume ls -q --filter label=…project=P --filter label=…volume=V
        projet=$(printf '%s\n' "$*" | sed -n 's/.*project=\([^ ]*\).*/\1/p')
        vol=$(printf '%s\n' "$*" | sed -n 's/.*compose\.volume=\([^ ]*\).*/\1/p')
        [ ! -d "$volumes/${projet}_$vol" ] || echo "${projet}_$vol"
        ;;
      create) mkdir -p "$volumes/$3"; echo "$3" ;;
      rm) shift 2; [ "$1" != -f ] || shift; rm -rf "${volumes:?}/$1" ;;
      *) exit 99 ;;
    esac
    ;;
  image)
    # image inspect <image> : présente, sauf si FAUX_IMAGES (liste séparée par des espaces) est posée
    # et ne la nomme pas.
    [ -n "${FAUX_IMAGES+x}" ] || exit 0
    case " $FAUX_IMAGES " in *" $3 "*) exit 0 ;; *) exit 1 ;; esac
    ;;
  inspect)
    format=$3
    case "$format" in
      *State.Status*) echo "running 0" ;;
      *Labels*) echo "image=${4#ctr-} faux/${4#ctr-}:1 sha256:faux${4#ctr-}" ;;
      *) exit 99 ;;
    esac
    ;;
  run)
    shift
    vol=""
    point=""
    while [ $# -gt 0 ]; do
      case $1 in
        --rm | -i) shift ;;
        --network) shift 2 ;;
        -v) vol=${2%%:*}; point=${2#*:}; point=${point%:ro}; shift 2 ;;
        *) break ;;
      esac
    done
    image=$1
    shift
    dir="$volumes/$vol"
    [ -d "$dir" ] || { echo "faux docker run : volume $vol inexistant" >&2; exit 99; }
    if [ "$point" = /var/lib/rmm-server ]; then
      # Image rmm-server : seule la sous-commande cert-fingerprint est prévue.
      [ "$1" = cert-fingerprint ] || exit 99
      d=$dir
      [ -f "$d/server-identity.key" ] || openssl rand 32 > "$d/server-identity.key"
      if [ ! -f "$d/agent-tls.crt" ]; then
        openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 1 \
          -subj "/CN=rmm agents" -keyout "$d/agent-tls.key" -out "$d/agent-tls.crt" 2>/dev/null
      fi
      empreinte "$d/agent-tls.crt"
      exit 0
    fi
    [ "$point" = /data ] && [ "$1" = sh ] && [ "$2" = -c ] || exit 99
    : "$image"
    # Image outil : la commande tourne sur l'hôte, /data remplacé par le répertoire du volume ;
    # chown est neutralisé (le test ne tourne pas en root).
    mkdir -p "$etat/bin"
    printf '#!/bin/sh\nexit 0\n' > "$etat/bin/chown"
    chmod 755 "$etat/bin/chown"
    commande=$(printf '%s' "$3" | sed "s#/data#$dir#g")
    PATH="$etat/bin:$PATH" sh -c "$commande"
    ;;
  *) echo "faux docker : appel non prévu : $*" >&2; exit 99 ;;
esac
